//! Builds links to the official trade website. Exile Lens never calls GGG's trade API itself:
//! the link opens in your browser and the search runs there like any normal website visit.

use serde_json::{json, Value};

static ITEMS_JSON: &str = include_str!("../data/trade2_items.json");

/// Base types and unique names the trade site knows; unknown ones are never sent.
pub static KNOWN: once_cell::sync::Lazy<(std::collections::HashSet<String>, std::collections::HashSet<String>)> = once_cell::sync::Lazy::new(|| {
    let (mut types, mut names) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    if let Ok(v) = serde_json::from_str::<Value>(ITEMS_JSON) {
        for g in v["result"].as_array().into_iter().flatten() {
            for e in g["entries"].as_array().into_iter().flatten() {
                if let Some(t) = e["type"].as_str() { types.insert(t.to_string()); }
                if let Some(n) = e["name"].as_str() { names.insert(n.to_string()); }
            }
        }
    }
    (types, names)
});

pub const USER_AGENT: &str = concat!("ExileLens/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Destinity13/exile-lens)");

pub fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Which offers a search asks for: "securable" = instant buyout (anyone can buy them at once, so
/// a fake cheap price does not survive), "online" = in-person offers of players who are online.
static STATUS: std::sync::Mutex<&'static str> = std::sync::Mutex::new("securable");

pub fn set_offers(mode: &str) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = if mode == "online" { "online" } else { "securable" };
}

pub fn offers() -> &'static str {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner())
}

fn block_file() -> std::path::PathBuf {
    crate::config::dir().join("trade-pause")
}

/// Remembers a pause ordered by the trade site (HTTP 429) as "<policy> <unix time it ends>".
fn save_block(policy: &str, secs: u64) {
    let until = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) + secs;
    let _ = std::fs::create_dir_all(crate::config::dir());
    let _ = std::fs::write(block_file(), format!("{policy} {until}\n"));
}

fn saved_block() -> Option<(String, u64)> {
    let s = std::fs::read_to_string(block_file()).ok()?;
    let mut it = s.split_whitespace();
    let (policy, until) = (it.next()?.to_string(), it.next()?.parse::<u64>().ok()?);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    // never trust a stored pause of more than two hours (a wrong clock must not lock the search)
    (until > now && until - now <= 7200).then(|| (policy, until - now))
}

pub fn empty_query() -> Value {
    json!({"query": {"status": {"option": offers()}, "stats": [{"type": "and", "filters": []}], "filters": {}}, "sort": {"price": "asc"}})
}

/// https://www.pathofexile.com/trade2/search/poe2/<league>?q=<query json>
pub fn site_link(league: &str, query: &Value) -> String {
    format!("https://www.pathofexile.com/trade2/search/poe2/{}?q={}", urlencode(league), urlencode(&query.to_string()))
}

// ---------------------------------------------------------------------------------------------
// Optional live search on the trade site's API (setting "Live trade search"). Same approach as
// the well-known community tools: only on the user's key press, strict self-imposed rate limit.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const BASE: &str = "https://www.pathofexile.com/api/trade2";

#[derive(Default)]
struct Policy {
    rules: Vec<(u32, u64)>,
    hits: VecDeque<Instant>,
    blocked_until: Option<Instant>,
}

pub struct Trade {
    agent: ureq::Agent,
    policies: Mutex<HashMap<String, Policy>>,
    /// rejected requests in a row; at 2 the live search switches itself off until restart
    rejected: Mutex<u32>,
    /// id of the newest price check; searches started for an older one stop before sending
    current: std::sync::atomic::AtomicU64,
}

thread_local! {
    static MY_CHECK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[derive(Debug)]
pub struct SearchResult {
    pub id: String,
    pub total: u64,
    pub result: Vec<String>,
}

impl Trade {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).user_agent(USER_AGENT).build();
        let t = Trade { agent, policies: Mutex::new(HashMap::new()), rejected: Mutex::new(0), current: Default::default() };
        // a pause the trade site ordered is kept across restarts
        if let Some((policy, left)) = saved_block() {
            t.policies.lock().unwrap_or_else(|e| e.into_inner()).entry(policy.clone()).or_insert_with(|| Policy { rules: Self::default_rules(&policy), ..Default::default() }).blocked_until = Some(Instant::now() + Duration::from_secs(left));
        }
        t
    }

    /// Is the live search usable right now, and if not, why (for the status list)
    pub fn state(&self) -> (bool, String) {
        if *self.rejected.lock().unwrap_or_else(|e| e.into_inner()) >= 2 {
            return (false, "paused itself after rejected requests, restart Exile Lens to try again".into());
        }
        let now = Instant::now();
        let left = self.policies.lock().unwrap_or_else(|e| e.into_inner()).values().filter_map(|p| p.blocked_until).filter(|b| *b > now).map(|b| (b - now).as_secs() + 1).max();
        match left {
            Some(s) => (false, format!("the trade site asked for a pause, {s} s left")),
            None => (true, format!("ready, {}", if offers() == "securable" { "instant buyout offers" } else { "in-person offers" })),
        }
    }

    fn default_rules(policy: &str) -> Vec<(u32, u64)> {
        if policy.contains("search") { vec![(3, 10), (10, 60), (25, 300)] } else { vec![(8, 5), (25, 60)] }
    }

    /// Takes a slot for one request, waiting at most 12 s in total. If the limit needs a longer
    /// pause (or the server asked us to back off) this fails instead of queueing requests.
    /// Marks this thread as working for price check `id` and makes it the newest one.
    pub fn begin(&self, id: u64) {
        MY_CHECK.with(|c| c.set(id));
        self.current.store(id, std::sync::atomic::Ordering::SeqCst);
    }

    /// Ties this thread to an existing price check without making it the newest one.
    pub fn follow(&self, id: u64) {
        MY_CHECK.with(|c| c.set(id));
    }

    fn superseded(&self) -> bool {
        let mine = MY_CHECK.with(|c| c.get());
        mine != 0 && mine != self.current.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn wait_turn(&self, policy: &str) -> Result<(), String> {
        let started = Instant::now();
        loop {
            if self.superseded() {
                return Err("superseded".into());
            }
            let wait = {
                let mut p = self.policies.lock().unwrap_or_else(|e| e.into_inner());
                let pol = p.entry(policy.to_string()).or_insert_with(|| Policy { rules: Self::default_rules(policy), ..Default::default() });
                let now = Instant::now();
                let mut wait = Duration::ZERO;
                if let Some(b) = pol.blocked_until {
                    if b > now {
                        return Err(format!("Trade search is cooling down, try again in {} s", (b - now).as_secs() + 1));
                    }
                }
                let longest = pol.rules.iter().map(|r| r.1).max().unwrap_or(60);
                while pol.hits.front().map_or(false, |t| now.duration_since(*t) > Duration::from_secs(longest)) {
                    pol.hits.pop_front();
                }
                for &(max, period) in &pol.rules {
                    let win = Duration::from_secs(period);
                    let inside: Vec<&Instant> = pol.hits.iter().filter(|t| now.duration_since(**t) < win).collect();
                    let m = max.max(2) as usize;
                    if inside.len() + 1 >= m {
                        let oldest = inside[inside.len() + 1 - m];
                        wait = wait.max(win.saturating_sub(now.duration_since(*oldest)) + Duration::from_millis(150));
                    }
                }
                if wait.is_zero() {
                    pol.hits.push_back(now);
                }
                wait
            };
            if wait.is_zero() {
                return Ok(());
            }
            if started.elapsed() + wait > Duration::from_secs(12) {
                return Err(format!("Trade search limit reached, try again in {} s", wait.as_secs() + 1));
            }
            std::thread::sleep(wait);
        }
    }

    fn learn(&self, policy: &str, resp: &ureq::Response) {
        let mut p = self.policies.lock().unwrap_or_else(|e| e.into_inner());
        let pol = p.entry(policy.to_string()).or_default();
        let Some(rules) = resp.header("X-Rate-Limit-Rules") else { return };
        let mut learned = Vec::new();
        let parse = |s: &str| -> Vec<Vec<u64>> { s.split(',').map(|part| part.split(':').filter_map(|x| x.parse().ok()).collect()).collect() };
        for r in rules.split(',') {
            let spec = resp.header(&format!("X-Rate-Limit-{}", r.trim())).map(parse).unwrap_or_default();
            let state = resp.header(&format!("X-Rate-Limit-{}-State", r.trim())).map(parse).unwrap_or_default();
            for (i, f) in spec.iter().enumerate() {
                if f.len() < 2 {
                    continue;
                }
                learned.push((f[0] as u32, f[1]));
                if let Some(st) = state.get(i) {
                    // active penalty from the server
                    if st.len() >= 3 && st[2] > 0 {
                        pol.blocked_until = Some(Instant::now() + Duration::from_secs(st[2]));
                        save_block(policy, st[2]);
                    }
                    // the server counts more hits than we sent (browser, other tools): when its
                    // counter is one below the limit, pause for that rule's whole window
                    else if !st.is_empty() && st[0] + 1 >= f[0] {
                        pol.blocked_until = Some(Instant::now() + Duration::from_secs(f[1]));
                        // remembered across restarts too: a fresh start must not use up the rest
                        save_block(policy, f[1]);
                    }
                }
            }
        }
        if !learned.is_empty() {
            pol.rules = learned;
        }
    }

    fn request(&self, policy: &str, req: ureq::Request, body: Option<&Value>) -> Result<Value, String> {
        if *self.rejected.lock().unwrap_or_else(|e| e.into_inner()) >= 2 {
            return Err("Live trade search paused itself after rejected requests. Restart Exile Lens to try again.".into());
        }
        for attempt in 0..2 {
            self.wait_turn(policy)?;
            let r = req.clone().set("Accept", "application/json");
            let res = match body { Some(b) => r.send_json(b.clone()), None => r.call() };
            match res {
                Ok(resp) => {
                    self.learn(policy, &resp);
                    *self.rejected.lock().unwrap_or_else(|e| e.into_inner()) = 0;
                    return resp.into_json::<Value>().map_err(|e| e.to_string());
                }
                // rate limited: never retry, respect the server's wait time
                Err(ureq::Error::Status(429, resp)) => {
                    let secs: u64 = resp.header("Retry-After").and_then(|v| v.parse().ok()).unwrap_or(60);
                    self.learn(policy, &resp);
                    self.policies.lock().unwrap_or_else(|e| e.into_inner()).entry(policy.to_string()).or_default().blocked_until = Some(Instant::now() + Duration::from_secs(secs));
                    save_block(policy, secs);
                    return Err(format!("Trade search is cooling down, try again in {secs} s"));
                }
                // any other rejection: never retry, count it
                Err(ureq::Error::Status(code, resp)) => {
                    *self.rejected.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                    let txt = resp.into_string().unwrap_or_default();
                    return Err(format!("Trade search error {code}: {}", txt.chars().take(160).collect::<String>()));
                }
                Err(e) => {
                    if attempt == 1 {
                        return Err(format!("Network error: {e}"));
                    }
                    std::thread::sleep(Duration::from_millis(800));
                }
            }
        }
        Err("Trade search unreachable".into())
    }

    pub fn search(&self, league: &str, query: &Value) -> Result<SearchResult, String> {
        let url = format!("{BASE}/search/poe2/{}", urlencode(league));
        let v = self.request("trade-search-request-limit", self.agent.post(&url), Some(query))?;
        Ok(SearchResult {
            id: v["id"].as_str().unwrap_or_default().to_string(),
            total: v["total"].as_u64().unwrap_or(0),
            result: v["result"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        })
    }

    /// Loads the details of the first `n` results. The site hands out 10 per request, so the
    /// requests run side by side (each still takes its turn in the rate limiter).
    pub fn fetch(&self, search: &SearchResult, n: usize) -> Result<Vec<Value>, String> {
        let ids: Vec<&String> = search.result.iter().take(n).collect();
        let mine = MY_CHECK.with(|c| c.get());
        let parts: Vec<Result<Vec<Value>, String>> = std::thread::scope(|s| {
            let handles: Vec<_> = ids
                .chunks(10)
                .map(|chunk| {
                    s.spawn(move || {
                        MY_CHECK.with(|c| c.set(mine));
                        let ids = chunk.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(",");
                        let url = format!("{BASE}/fetch/{ids}?query={}", search.id);
                        let v = self.request("trade-fetch-request-limit", self.agent.get(&url), None)?;
                        Ok(v["result"].as_array().map(|a| a.iter().filter(|x| !x.is_null()).cloned().collect()).unwrap_or_default())
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("fetch failed".into()))).collect()
        });
        let mut out = Vec::new();
        let mut first_err = None;
        for p in parts {
            match p {
                Ok(v) => out.extend(v),
                Err(e) => first_err = first_err.or(Some(e)),
            }
        }
        // some offers are better than none: only fail when nothing came back
        match (out.is_empty(), first_err) {
            (true, Some(e)) => Err(e),
            _ => Ok(out),
        }
    }

    #[allow(dead_code)]
    pub fn search_url(league: &str, search_id: &str) -> String {
        format!("https://www.pathofexile.com/trade2/search/poe2/{}/{search_id}", urlencode(league))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_never_exceeds_and_never_queues() {
        let t = Trade::new();
        t.policies.lock().unwrap_or_else(|e| e.into_inner()).insert("p".into(), Policy { rules: vec![(5, 60)], ..Default::default() });
        // limit 5 per 60 s: we allow 4, the 5th is refused instead of waiting a minute
        for _ in 0..4 {
            assert!(t.wait_turn("p").is_ok());
        }
        assert!(t.wait_turn("p").is_err());
        assert_eq!(t.policies.lock().unwrap_or_else(|e| e.into_inner())["p"].hits.len(), 4);
    }

    #[test]
    fn blocked_means_no_request() {
        let t = Trade::new();
        t.policies.lock().unwrap_or_else(|e| e.into_inner()).insert("p".into(), Policy { rules: vec![(5, 10)], blocked_until: Some(Instant::now() + Duration::from_secs(30)), ..Default::default() });
        assert!(t.wait_turn("p").is_err());
        *t.rejected.lock().unwrap_or_else(|e| e.into_inner()) = 2;
        assert!(t.request("p", t.agent.get("http://127.0.0.1:9/never"), None).is_err());
    }

    #[test]
    fn unknown_types_are_not_searchable() {
        assert!(KNOWN.0.contains("Sapphire Ring"));
        assert!(!KNOWN.0.contains("Totally Made Up Base"));
    }
}
