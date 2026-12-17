//! Everything that is the same on Linux and Windows: the services behind the panel, the command
//! handling and the price check itself. The window, the hotkey, the keys sent to the game and
//! the clipboard live in the platform modules.

use crate::{build, clientlog, config, history, icons, ninja, parser, platform, pricing, trade, updater};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const NO_ITEM: &str = "no-item";
/// design size of the panel in CSS pixels; the page scales itself to the real window width
pub const PANEL_W: i32 = 500;
pub const PANEL_H: i32 = 940;

static CHECK_ID: AtomicU64 = AtomicU64::new(0);

/// Messages from worker threads / the hotkey to the UI thread
pub enum Ui {
    /// read the clipboard once on the UI thread and hand the text back
    #[allow(dead_code)]
    ReadClip(mpsc::Sender<Option<String>>),
    Command(String),
    Render(Value),
    Status(String),
}

/// What the command handling needs from the window of each platform
pub trait Shell {
    fn eval(&self, js: &str);
    fn show(&mut self);
    fn hide(&mut self);
    fn visible(&self) -> bool;
    /// settings changed (side, margins, size): move / resize the panel
    fn place(&mut self, s: &config::Settings);
    /// content height as a share of the panel width: clicks below it go to the game
    fn content_ratio(&mut self, r: f64);
    fn drag_start(&mut self);
    fn read_clip(&mut self, reply: mpsc::Sender<Option<String>>);
    fn quit(&mut self);
}

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Panel size factor: desktop scaling (1.0 = 100 %) times the user's own size setting.
pub fn panel_scale(s: &config::Settings, desktop: f64) -> f64 {
    let auto = if desktop > 0.0 { desktop.clamp(1.0, 3.0) } else { 1.0 };
    (s.scale.clamp(0.6, 2.5) * auto).clamp(0.6, 4.0)
}

/// Loads fresh poe.ninja prices on a copy, so a price check never waits for the download.
pub fn refresh_shared(ninja: &Mutex<ninja::Ninja>) {
    let mut copy = lock(ninja).clone();
    let r = copy.refresh();
    let uniques: usize = copy.uniques.values().map(|v| v.len()).sum();
    eprintln!("[ninja] league {:?}: {} prices, {} uniques, 1 div = {:.0} ex{}", copy.league, copy.prices.len(), uniques, copy.div_in_ex, r.err().map(|e| format!(", error: {e}")).unwrap_or_default());
    let mut n = lock(ninja);
    if n.league == copy.league {
        *n = copy;
    }
}

/// The page and its fonts are built into the program. With EXILE_LENS_DEBUG set, files in a
/// `ui` folder next to the program are used instead (for development).
pub fn serve_ui(path: &str) -> (Vec<u8>, &'static str) {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let mime = if path.ends_with(".woff2") { "font/woff2" } else if path.ends_with(".ttf") { "font/ttf" } else { "text/html; charset=utf-8" };
    if std::env::var_os("EXILE_LENS_DEBUG").is_some() && !path.contains("..") {
        let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("ui")));
        if let Some(b) = dir.and_then(|d| std::fs::read(d.join(path)).ok()) {
            return (b, mime);
        }
    }
    let body: &[u8] = match path {
        "index.html" => include_bytes!("../ui/index.html"),
        "fonts/text.woff2" => include_bytes!("../ui/fonts/text.woff2"),
        "fonts/text-italic.woff2" => include_bytes!("../ui/fonts/text-italic.woff2"),
        "fonts/caps.woff2" => include_bytes!("../ui/fonts/caps.woff2"),
        _ => &[],
    };
    (body.to_vec(), if body.is_empty() { "application/octet-stream" } else { mime })
}

#[derive(Clone)]
pub struct Services {
    pub settings: Arc<Mutex<config::Settings>>,
    pub league: Arc<Mutex<String>>,
    pub ninja: Arc<Mutex<ninja::Ninja>>,
    pub trade: Arc<trade::Trade>,
    pub watch: Arc<Mutex<Vec<Value>>>,
    pub last_result: Arc<Mutex<Option<Value>>>,
    last_item: Arc<Mutex<Option<(parser::Item, f64)>>>,
    /// the item of the newest check (for "I wear this")
    last_parsed: Arc<Mutex<Option<parser::Item>>>,
    /// a copy + clipboard read is running (never two at once)
    busy: Arc<Mutex<bool>>,
    weighing: Arc<Mutex<bool>>,
    /// finished price checks of the last minutes: the same item again costs no new search
    cache: Arc<Mutex<Vec<(String, Instant, Value)>>>,
    pub tx: mpsc::Sender<Ui>,
}

impl Services {
    pub fn new(tx: mpsc::Sender<Ui>) -> Self {
        let s = config::load();
        Services {
            league: Arc::new(Mutex::new(s.league.clone())),
            ninja: Arc::new(Mutex::new(ninja::Ninja::new(&s.league))),
            settings: Arc::new(Mutex::new(s)),
            trade: Arc::new(trade::Trade::new()),
            watch: Default::default(),
            last_result: Default::default(),
            last_item: Default::default(),
            last_parsed: Default::default(),
            busy: Default::default(),
            weighing: Default::default(),
            cache: Default::default(),
            tx,
        }
    }

    fn send(&self, cmd: Value) {
        let _ = self.tx.send(Ui::Command(cmd.to_string()));
    }

    /// Background work that never touches the game: league and prices from poe.ninja, price
    /// alerts, the read-only game log and the update check.
    pub fn start_background(&self) {
        let sv = self.clone();
        std::thread::spawn(move || {
            // what sends the copy shortcut first: the hotkey must work right after the start
            if let Err(e) = platform::warm_up() {
                let _ = sv.tx.send(Ui::Status(e));
            }
            if lock(&sv.league).is_empty() {
                let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).user_agent(trade::USER_AGENT).build();
                let pick = agent
                    .get("https://poe.ninja/poe2/api/economy/leagues")
                    .call()
                    .ok()
                    .and_then(|r| r.into_json::<Value>().ok())
                    .and_then(|v| v.as_array().and_then(|a| a.first()).and_then(|l| l["id"].as_str().map(String::from)))
                    .unwrap_or_else(|| {
                        eprintln!("[ninja] league list not reachable, using Standard");
                        "Standard".into()
                    });
                *lock(&sv.league) = pick;
            }
            let l = lock(&sv.league).clone();
            lock(&sv.ninja).league = l;
            refresh_shared(&sv.ninja);
        });
        // price alerts: poe.ninja at most every 30 minutes (third-party site, not GGG)
        let sv = self.clone();
        std::thread::spawn(move || {
            let mut fired: std::collections::HashSet<String> = Default::default();
            loop {
                std::thread::sleep(Duration::from_secs(60));
                let stale = !lock(&sv.ninja).fresh();
                if stale {
                    refresh_shared(&sv.ninja);
                }
                let list = lock(&sv.watch).clone();
                if list.iter().all(|w| w["target"].as_f64().is_none()) {
                    continue;
                }
                let n = lock(&sv.ninja);
                for w in &list {
                    let (Some(name), Some(target)) = (w["name"].as_str(), w["target"].as_f64()) else { continue };
                    if let Some(p) = n.lookup(name) {
                        let key = format!("{name}@{target}");
                        if p.exalted <= target && !fired.contains(&key) {
                            platform::notify("Price alert", &format!("{name} is now {:.1} ex (your target {target} ex)", p.exalted));
                            fired.insert(key);
                        } else if p.exalted > target * 1.05 {
                            fired.remove(&key);
                        }
                    }
                }
            }
        });
        // game log watcher (read-only)
        let sv = self.clone();
        let path = config::find_client_log(&lock(&self.settings));
        std::thread::spawn(move || {
            let mut log = clientlog::ClientLog::new(path);
            sv.send(json!({"cmd": "char", "s": log.state}));
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                if log.poll() {
                    for t in log.new_trades.drain(..) {
                        let pos = match (t.left, t.top) { (Some(l), Some(tp)) => format!("\nTab {} at left {l}, top {tp}", t.tab), _ => String::new() };
                        platform::notify("Trade request", &format!("{} wants {} for {} {}{pos}", t.buyer, t.item, t.amount, t.currency));
                    }
                    sv.send(json!({"cmd": "char", "s": log.state}));
                }
            }
        });
        updater::start(self.clone());
    }
}

pub struct Core {
    pub sv: Services,
    pinned: bool,
    last_check: Instant,
    debug: bool,
}

impl Core {
    pub fn new(sv: Services) -> Self {
        Core { sv, pinned: false, last_check: Instant::now() - Duration::from_secs(5), debug: std::env::var_os("EXILE_LENS_DEBUG").is_some() }
    }

    pub fn handle(&mut self, m: Ui, shell: &mut dyn Shell) {
        let sv = &self.sv;
        match m {
            Ui::ReadClip(reply) => shell.read_clip(reply),
            Ui::Status(s) => shell.eval(&format!("window.el && el.status({})", json!(s))),
            Ui::Render(v) => {
                if let (Ok(it), Some(f)) = (serde_json::from_value::<parser::Item>(v["item"].clone()), v["estimate"]["fair"].as_f64()) {
                    *lock(&sv.last_item) = Some((it, f));
                }
                *lock(&sv.last_result) = Some(v.clone());
                shell.eval(&format!("el.render({v})"));
                // the live estimate arriving later must not reopen a panel the user closed
                if !(v["update"].as_bool().unwrap_or(false) && !shell.visible()) {
                    shell.show();
                }
            }
            Ui::Command(body) => {
                let v: Value = serde_json::from_str(&body).unwrap_or(json!({}));
                if self.debug {
                    eprintln!("[cmd] {}", v["cmd"].as_str().unwrap_or("?"));
                }
                self.command(v, shell);
            }
        }
    }

    /// The build or the worn items changed: show the current item's fit again.
    fn refit(&mut self, shell: &mut dyn Shell) {
        let sv = &self.sv;
        let Some(it) = lock(&sv.last_parsed).clone() else { return };
        let fit = build::fit(&it).unwrap_or(Value::Null);
        shell.eval(&format!("window.el && el.refit({fit})"));
    }

    fn command(&mut self, v: Value, shell: &mut dyn Shell) {
        let sv = &self.sv;
        match v["cmd"].as_str().unwrap_or("") {
            "price-check" | "price_check" => {
                // one check at a time, and at most one per 450 ms (a held key repeats)
                if *lock(&sv.busy) || self.last_check.elapsed() < Duration::from_millis(450) {
                    return;
                }
                self.last_check = Instant::now();
                *lock(&sv.busy) = true;
                let (sv, debug) = (sv.clone(), self.debug);
                std::thread::spawn(move || {
                    let t0 = Instant::now();
                    // step 1 (never two at once): one copy in the game, one clipboard read
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| platform::read_item(&sv.settings, &sv.tx, debug)))
                        .unwrap_or_else(|_| Err("Internal error while reading this item".into()));
                    *lock(&sv.busy) = false;
                    let item = match r {
                        Ok(item) => item,
                        Err(e) => {
                            eprintln!("[check] no result after {} ms: {e}", t0.elapsed().as_millis());
                            let _ = sv.tx.send(if e == NO_ITEM {
                                // same key without an item under the cursor closes the panel
                                Ui::Command(json!({"cmd": "hide", "force": true}).to_string())
                            } else {
                                Ui::Render(json!({"kind": "error", "note": e}))
                            });
                            return;
                        }
                    };
                    // step 2: prices. A newer check replaces this one at any point.
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| price_item(item, &sv, t0)));
                    if r.is_err() {
                        let _ = sv.tx.send(Ui::Render(json!({"kind": "error", "note": "Internal error while pricing this item"})));
                    }
                });
            }
            "hide" => {
                if !self.pinned || v["force"].as_bool().unwrap_or(false) {
                    shell.hide();
                }
            }
            "loading" => {
                shell.eval(&format!("el.loading({})", v["item"]));
                shell.show();
            }
            "show" | "toggle" => {
                if shell.visible() {
                    shell.hide()
                } else {
                    if let Some(v) = lock(&sv.last_result).clone() {
                        shell.eval(&format!("el.render({v})"));
                    }
                    shell.show()
                }
            }
            "open" => {
                if let Some(u) = v["url"].as_str() {
                    // only these sites are ever opened, and always in the user's own browser
                    if u.starts_with("https://www.pathofexile.com/") || u.starts_with("https://poe.ninja/") || u.starts_with(updater::REPO_URL) {
                        platform::open_url(u);
                    }
                }
            }
            "analyze" => {
                let Some((item, fair)) = lock(&sv.last_item).clone() else { return };
                if *lock(&sv.weighing) || !lock(&sv.settings).live_trade {
                    return;
                }
                *lock(&sv.weighing) = true;
                let sv = sv.clone();
                std::thread::spawn(move || {
                    // belongs to the current check: the next Alt+E stops it before its next search
                    sv.trade.follow(CHECK_ID.load(SeqCst));
                    let l = lock(&sv.league).clone();
                    let n = lock(&sv.ninja).clone();
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        pricing::weigh_mods(&item, fair, &sv.trade, &n, &l, |w| sv.send(json!({"cmd": "weight", "w": w})))
                    }));
                    sv.send(json!({"cmd": "weight-done"}));
                    *lock(&sv.weighing) = false;
                });
            }
            "char" => shell.eval(&format!("el.charState({})", v["s"])),
            "market-list" => {
                let sv = sv.clone();
                std::thread::spawn(move || {
                    let stale = !lock(&sv.ninja).fresh();
                    if stale {
                        refresh_shared(&sv.ninja);
                    }
                    let n = lock(&sv.ninja);
                    let mut list: Vec<Value> = n
                        .prices
                        .values()
                        .map(|p| {
                            let icon = icons::by_name(&p.name).map(|i| i.url);
                            json!({"name": p.name, "ex": p.exalted, "div": p.divine, "ch": p.change7d, "vol": p.volume, "cat": p.category, "spark": p.sparkline, "icon": icon})
                        })
                        .collect();
                    for v in n.uniques.values() {
                        for p in v {
                            let nm = if p.corrupted { format!("{} (corrupted)", p.name) } else { p.name.clone() };
                            list.push(json!({"name": nm, "ex": p.exalted, "div": p.divine, "ch": p.change7d, "vol": p.listings, "cat": p.category, "spark": p.sparkline, "icon": p.icon, "unique": true, "base": p.base}));
                        }
                    }
                    list.sort_by(|a, b| b["ex"].as_f64().partial_cmp(&a["ex"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
                    sv.send(json!({"cmd": "market-data", "list": list, "div": n.div_in_ex, "league": n.league}));
                });
            }
            "market-data" => shell.eval(&format!("el.market({})", v)),
            "history" => {
                let l = lock(&sv.league).clone();
                let name = v["name"].as_str().unwrap_or("").to_string();
                let s = history::series(&l, &name);
                shell.eval(&format!("el.history({}, {})", json!(name), json!(s)));
            }
            "copy" => {
                // copies text for the user to paste (never typed into the game by us)
                if let Some(t) = v["text"].as_str() {
                    platform::set_clipboard(t);
                }
            }
            "watch-set" => *lock(&sv.watch) = v["list"].as_array().cloned().unwrap_or_default(),
            "settings-get" => {
                let s = lock(&sv.settings).clone();
                shell.eval(&format!("el.settings({}, {})", json!(s), json!(lock(&sv.league).clone())));
                shell.eval(&format!("el.about({})", json!({"version": env!("CARGO_PKG_VERSION"), "update": updater::state()})));
            }
            "settings-set" => {
                if let Ok(ns) = serde_json::from_value::<config::Settings>(v["s"].clone()) {
                    config::save(&ns);
                    shell.place(&ns);
                    if !ns.league.is_empty() {
                        *lock(&sv.league) = ns.league.clone();
                    }
                    *lock(&sv.settings) = ns;
                }
            }
            "size" => shell.content_ratio(v["r"].as_f64().unwrap_or(0.0)),
            "drag-start" => shell.drag_start(),
            "weight" => shell.eval(&format!("el.weight({})", v["w"])),
            "weight-done" => shell.eval("el.weightDone()"),
            "pin" => self.pinned = v["on"].as_bool().unwrap_or(false),
            // from the updater thread: tell the page (a note in the footer and in Settings)
            "update-state" => shell.eval(&format!("window.el && el.about({})", json!({"version": env!("CARGO_PKG_VERSION"), "update": updater::state()}))),
            "update-check" => updater::check_now(sv.clone()),
            "update-install" => updater::install_now(sv.clone()),
            // the new version is in place: start it and leave
            "restart" => {
                if !shell.visible() || v["force"].as_bool().unwrap_or(false) {
                    if updater::spawn_new() {
                        shell.quit();
                    }
                }
            }
            // developer test only (EXILE_LENS_DEBUG): rate an item text from a file, never
            // touches the game or the trade site
            c if self.debug && c.starts_with("test-item:") => {
                let path = c["test-item:".len()..].to_string();
                let sv = sv.clone();
                std::thread::spawn(move || {
                    let Some(item) = std::fs::read_to_string(&path).ok().and_then(|t| parser::parse(&t)) else { return };
                    *lock(&sv.last_parsed) = Some(item.clone());
                    let fit = build::fit(&item).unwrap_or(Value::Null);
                    let l = lock(&sv.league).clone();
                    let mut n = lock(&sv.ninja).clone();
                    let res = pricing::price_check(item, &mut n, &l, None);
                    if let Ok(mut v) = serde_json::to_value(&res) {
                        v["build"] = fit;
                        let _ = sv.tx.send(Ui::Render(v));
                    }
                });
            }
            c if self.debug && c.starts_with("test-json:") => {
                if let Some(v) = std::fs::read_to_string(&c["test-json:".len()..]).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
                    let _ = sv.tx.send(Ui::Render(v));
                }
            }
            c if self.debug && c.starts_with("tab:") => shell.eval(&format!("state.tab={}; render()", json!(&c[4..]))),
            "ui-ready" => eprintln!("[ui] page loaded, version {}", env!("CARGO_PKG_VERSION")),
            // ---- build aware checks ----
            "build-get" => shell.eval(&format!("window.el && el.buildState({})", build::overview())),
            "build-import" => {
                // the player clicked the button: the clipboard is read once, for the build code
                // (through the window on Linux, so it works the same in every display mode)
                let (rtx, rrx) = mpsc::channel();
                shell.read_clip(rtx);
                let sv = sv.clone();
                std::thread::spawn(move || {
                    // every way to read the clipboard is tried in turn: desktops hand text from
                    // browsers over differently, and one of them may come back cut or empty
                    let mut tried: Vec<String> = Vec::new();
                    let mut r: Result<build::Build, String> = Err("The clipboard is empty. Copy the Path of Building code first.".into());
                    let gtk = rrx.recv_timeout(Duration::from_secs(2)).ok().flatten();
                    let sources: Vec<(&str, Box<dyn Fn() -> Option<String>>)> = vec![
                        ("window", Box::new(move || gtk.clone())),
                        ("system", Box::new(platform::get_clipboard)),
                        ("desktop", Box::new(platform::clipboard_fallback)),
                    ];
                    for (name, get) in sources {
                        let Some(t) = get().filter(|t| !t.trim().is_empty()) else {
                            eprintln!("[build] {name} clipboard: empty");
                            continue;
                        };
                        if tried.contains(&t) {
                            continue;
                        }
                        let head: String = t.trim().chars().take(6).collect();
                        let res = build::import(&t);
                        eprintln!("[build] {name} clipboard: {} chars, starts {head:?}: {}", t.len(), if res.is_ok() { "ok".to_string() } else { res.as_ref().err().cloned().unwrap_or_default() });
                        tried.push(t);
                        let ok = res.is_ok();
                        r = res;
                        if ok {
                            break;
                        }
                    }
                    match &r {
                        Ok(b) => eprintln!("[build] loaded {} {} with {} items", b.class, b.ascendancy, b.items.len()),
                        Err(e) => eprintln!("[build] import failed: {e}"),
                    }
                    let msg = match &r {
                        Ok(b) => json!({"ok": true, "text": format!("Loaded {} {}, {} items", b.class, b.ascendancy, b.items.len())}),
                        Err(e) => json!({"ok": false, "text": e}),
                    };
                    sv.send(json!({"cmd": "build-done", "msg": msg}));
                });
            }
            "build-done" => {
                shell.eval(&format!("window.el && el.buildState({}, {})", build::overview(), v["msg"]));
                self.refit(shell);
            }
            "build-clear" => {
                build::clear();
                shell.eval(&format!("window.el && el.buildState({})", build::overview()));
                self.refit(shell);
            }
            "wear" => {
                let it = lock(&sv.last_parsed).clone();
                if let (Some(slot), Some(it)) = (v["slot"].as_str(), it) {
                    build::wear(slot, it);
                    shell.eval(&format!("window.el && el.buildState({})", build::overview()));
                    self.refit(shell);
                }
            }
            "unwear" => {
                if let Some(slot) = v["slot"].as_str() {
                    build::unwear(slot);
                    shell.eval(&format!("window.el && el.buildState({})", build::overview()));
                }
            }
            "quit" => {
                // quit on purpose: the global shortcut must not start it again (see platform::main)
                let _ = std::fs::write(config::dir().join("stopped"), "quit from the tray or panel\n");
                shell.quit()
            }
            _ => {}
        }
    }
}

/// Step 2 of a price check: show the item at once with everything known locally (rolls, tiers,
/// poe.ninja), then add the live offers. Stops quietly when a newer check has started.
fn price_item(item: parser::Item, sv: &Services, t0: Instant) {
    let id = CHECK_ID.fetch_add(1, SeqCst) + 1;
    *lock(&sv.last_parsed) = Some(item.clone());
    let fit = build::fit(&item).unwrap_or(Value::Null);
    sv.trade.begin(id);
    let newest = || CHECK_ID.load(SeqCst) == id;
    let read_ms = t0.elapsed().as_millis();
    let l = lock(&sv.league).clone();
    let mut n = lock(&sv.ninja).clone();
    let live = lock(&sv.settings).live_trade;
    let key = serde_json::to_string(&item).unwrap_or_default();
    {
        let mut cache = lock(&sv.cache);
        cache.retain(|(_, at, _)| at.elapsed() < Duration::from_secs(300));
        if let Some((_, _, v)) = cache.iter().find(|(k, _, _)| *k == key) {
            let mut v = v.clone();
            v["build"] = fit.clone();
            let _ = sv.tx.send(Ui::Render(v));
            eprintln!("[check] item read {read_ms} ms, shown from the last check of this item (no new search)");
            return;
        }
    }
    let mut quick = pricing::price_check(item.clone(), &mut n, &l, None);
    // everything except plain currency gets live offers: rares, magic items and uniques
    let wants_live = live && quick.kind != "ninja" && quick.kind != "error";
    if wants_live && quick.kind == "eval" {
        quick.note = "Checking live listings\u{2026}".into();
    }
    if let Ok(mut v) = serde_json::to_value(&quick) {
        if wants_live {
            v["pending"] = json!(true);
        }
        v["build"] = fit.clone();
        if newest() {
            let _ = sv.tx.send(Ui::Render(v));
        }
    }
    let shown_ms = t0.elapsed().as_millis();
    if !wants_live {
        eprintln!("[check] item read {read_ms} ms, shown {shown_ms} ms ({})", quick.kind);
        return;
    }
    let full = pricing::price_check(item, &mut n, &l, Some(&sv.trade));
    if !newest() {
        eprintln!("[check] item read {read_ms} ms, shown {shown_ms} ms, live search replaced by a newer check");
        return;
    }
    if let Ok(mut v) = serde_json::to_value(&full) {
        if full.estimate.is_some() {
            let mut cache = lock(&sv.cache);
            cache.push((key, Instant::now(), v.clone()));
            if cache.len() > 40 {
                cache.remove(0);
            }
        }
        v["update"] = json!(true);
        v["build"] = fit;
        let _ = sv.tx.send(Ui::Render(v));
    }
    eprintln!(
        "[check] item read {read_ms} ms, shown {shown_ms} ms, live offers {} ms{}",
        t0.elapsed().as_millis(),
        if full.estimate.is_none() && !full.note.is_empty() { format!(" ({})", full.note) } else { String::new() }
    );
}
