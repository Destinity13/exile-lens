//! Price check: builds the trade query from the parsed item, relaxes it until enough comparable
//! listings exist, removes fake / price-fixer listings and computes our own estimate.

use crate::ninja::Ninja;
use crate::parser::{Item, ModKind};
use crate::stats::{self, MatchedMod};
use crate::trade;
use once_cell::sync::Lazy;
use serde::Serialize;
use serde_json::{json, Value};

static BASES: Lazy<Vec<&'static str>> = Lazy::new(|| include_str!("../data/bases.txt").lines().collect());

#[derive(Debug, Clone, Serialize)]
pub struct Listing {
    pub exalted: f64,
    pub amount: f64,
    pub currency: String,
    pub account: String,
    pub age_hours: f64,
    pub kept: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModInfo {
    pub text: String,
    pub kind: ModKind,
    pub affix: String,
    pub tier: Option<u32>,
    pub roll_pct: Option<f64>,
    pub searched: bool,
    pub dropped: bool,
    pub matched: bool,
    pub tier_count: Option<u32>,
    pub best_at_ilvl: Option<u32>,
    pub range: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Summary {
    pub open_prefix: i32,
    pub open_suffix: i32,
    pub possible: Vec<crate::tiers::Possible>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Estimate {
    pub fast: f64,
    pub fair: f64,
    pub high: f64,
    pub n: usize,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PriceResult {
    pub kind: String, // "ninja" | "trade" | "error"
    pub item: Item,
    pub mods: Vec<ModInfo>,
    pub estimate: Option<Estimate>,
    pub listings: Vec<Listing>,
    pub total: u64,
    pub url: Option<String>,
    pub div_in_ex: f64,
    pub ninja: Option<crate::ninja::NinjaPrice>,
    pub note: String,
    pub league: String,
    pub summary: Option<Summary>,
    pub icons: std::collections::HashMap<String, crate::icons::Icon>,
    pub item_icon: Option<String>,
    pub score: Option<f64>,
    /// own long-term history: (unix time, divine)
    pub history: Vec<(u64, f64)>,
}

pub fn base_type(item: &Item) -> String {
    if item.rarity == "Magic" || item.rarity == "Normal" {
        let n = if item.rarity == "Magic" { &item.base_type } else { &item.name };
        if let Some(b) = BASES.iter().find(|b| n.contains(**b)) {
            return b.to_string();
        }
    }
    item.base_type.clone()
}

fn is_stackable(item: &Item) -> bool {
    let c = item.item_class.to_lowercase();
    item.rarity == "Currency"
        || c.contains("stackable")
        || c.contains("currency")
        || c.contains("omen")
        || c.contains("socketable")
        || c.contains("rune")
        || c.contains("essence")
        || c.contains("fragment")
        || c.contains("splinter")
        || c.contains("catalyst")
}

/// Importance used for relaxing: higher = keep longer. Good tier + high roll = important.
fn importance(m: &MatchedMod) -> f64 {
    let tier = m.line.tier.unwrap_or(3) as f64;
    let roll = m.line.roll_pct.unwrap_or(50.0);
    let kind_bonus = match m.line.kind {
        ModKind::Fractured | ModKind::Desecrated => 3.0,
        _ => 0.0,
    };
    10.0 - tier + roll / 50.0 + kind_bonus
}

fn stat_filter(m: &MatchedMod) -> Option<Value> {
    let id = m.stat_id.as_ref()?;
    let v = m.value?;
    let f = if v >= 0.0 {
        json!({"id": id, "value": {"min": (v * 0.85).floor()}})
    } else {
        json!({"id": id, "value": {"max": (v * 0.85).ceil()}})
    };
    Some(f)
}

fn build_query(item: &Item, mods: &[&MatchedMod]) -> Value {
    let mut q = trade::empty_query();
    let query = q["query"].as_object_mut().unwrap();
    let mut type_filters = json!({});
    let mut misc = json!({});
    if item.rarity == "Unique" {
        query.insert("name".into(), json!(item.name));
        query.insert("type".into(), json!(item.base_type));
        type_filters["rarity"] = json!({"option": "unique"});
    } else {
        query.insert("type".into(), json!(base_type(item)));
        if item.rarity == "Rare" || item.rarity == "Magic" {
            type_filters["rarity"] = json!({"option": "nonunique"});
        }
        if let Some(il) = item.item_level {
            if mods.is_empty() {
                type_filters["ilvl"] = json!({"min": il});
            }
        }
    }
    if item.corrupted {
        misc["corrupted"] = json!({"option": "true"});
    }
    if let Some(q) = item.quality {
        if item.item_class.contains("Gem") && q > 0 {
            type_filters["quality"] = json!({"min": q});
        }
    }
    if let Some(l) = item.gem_level {
        misc["gem_level"] = json!({"min": l});
    }
    let filters: Vec<Value> = mods.iter().filter_map(|m| stat_filter(m)).collect();
    query.get_mut("stats").unwrap()[0]["filters"] = json!(filters);
    let f = query.get_mut("filters").unwrap();
    if type_filters.as_object().map_or(false, |o| !o.is_empty()) {
        f["type_filters"] = json!({"filters": type_filters});
    }
    if misc.as_object().map_or(false, |o| !o.is_empty()) {
        f["misc_filters"] = json!({"filters": misc});
    }
    q
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v:.1}") }
}

fn age_hours(indexed: &str) -> f64 {
    let p = |a: usize, b: usize| indexed.get(a..b).and_then(|s| s.parse::<i64>().ok());
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi)) = (p(0, 4), p(5, 7), p(8, 10), p(11, 13), p(14, 16)) else { return 0.0 };
    let t = days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(t);
    ((now - t) as f64 / 3600.0).max(0.0)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn weighted_quantile(v: &[(f64, f64)], q: f64) -> f64 {
    let total: f64 = v.iter().map(|x| x.1).sum();
    let mut acc = 0.0;
    for (p, w) in v {
        acc += w;
        if acc >= q * total {
            return *p;
        }
    }
    v.last().map(|x| x.0).unwrap_or(0.0)
}

/// Turns raw listings (sorted by price) into our estimate: one listing per seller, bait prices
/// and stale cheap listings removed, newer listings weigh more.
pub fn estimate(listings: &mut [Listing]) -> Option<Estimate> {
    let mut seen = std::collections::HashSet::new();
    for l in listings.iter_mut() {
        if !seen.insert(l.account.clone()) {
            l.kept = false;
            l.reason = "same seller".into();
        }
    }
    let idx: Vec<usize> = (0..listings.len()).filter(|&i| listings[i].kept).collect();
    let mut start = 0;
    while start + 2 < idx.len() && start < 5 {
        if listings[idx[start]].exalted < 0.5 * listings[idx[start + 2]].exalted {
            listings[idx[start]].kept = false;
            listings[idx[start]].reason = "bait price".into();
            start += 1;
        } else {
            break;
        }
    }
    let kept: Vec<f64> = listings.iter().filter(|l| l.kept).map(|l| l.exalted).collect();
    if kept.len() >= 6 {
        let median = kept[kept.len() / 2];
        for l in listings.iter_mut().filter(|l| l.kept) {
            if l.age_hours > 24.0 * 21.0 && l.exalted < 0.6 * median {
                l.kept = false;
                l.reason = "stale and cheap".into();
            }
        }
    }
    let v: Vec<(f64, f64)> = listings.iter().filter(|l| l.kept).map(|l| (l.exalted, (-l.age_hours / 240.0).exp().max(0.15))).collect();
    if v.is_empty() {
        return None;
    }
    let (fast, fair, high) = (weighted_quantile(&v, 0.15), weighted_quantile(&v, 0.35), weighted_quantile(&v, 0.65));
    let spread = if fast > 0.0 { high / fast } else { 99.0 };
    let n = v.len();
    let confidence = if n >= 10 && spread <= 2.0 { "high" } else if n >= 5 && spread <= 3.5 { "medium" } else { "low" };
    Some(Estimate { fast, fair, high, n, confidence: confidence.into() })
}

fn listing_from(v: &Value, ninja: &Ninja) -> Option<Listing> {
    let p = &v["listing"]["price"];
    let amount = p["amount"].as_f64()?;
    let currency = p["currency"].as_str()?.to_string();
    let exalted = ninja.to_exalted(amount, &currency)?;
    Some(Listing {
        exalted,
        amount,
        currency,
        account: v["listing"]["account"]["name"].as_str().unwrap_or("?").to_string(),
        age_hours: age_hours(v["listing"]["indexed"].as_str().unwrap_or("")),
        kept: true,
        reason: String::new(),
    })
}

/// Live market search with relaxing: drops the least important modifier until enough
/// comparable listings exist, then fetches the 30 cheapest and estimates.
fn live_search(item: &Item, cands: &[&MatchedMod], trade: &trade::Trade, ninja: &Ninja, league: &str, res: &mut PriceResult) -> Vec<String> {
    let mut dropped = Vec::new();
    // never send a search the trade site would reject: the base type (and unique name) must be known
    let q0 = build_query(item, &[]);
    let type_ok = q0["query"]["type"].as_str().map_or(false, |t| trade::KNOWN.0.contains(t));
    let name_ok = q0["query"]["name"].as_str().map_or(true, |n| trade::KNOWN.1.contains(n));
    if !type_ok || !name_ok {
        res.note = "This item type is not in the trade list of this version. Use the trade site button.".into();
        return dropped;
    }
    // The trade site allows about 30 searches in 5 minutes, so one item may cost two at most:
    // first with its four most important modifiers, and only if that finds too few comparable
    // offers, once more with the two most important.
    let mut search: Option<trade::SearchResult> = None;
    let mut used_n = cands.len().min(4);
    for round in 0..2 {
        let used: Vec<&MatchedMod> = cands[..used_n].to_vec();
        match trade.search(league, &build_query(item, &used)) {
            Ok(s) => {
                let enough = s.total >= 8 || used_n <= 2;
                // keep the wider search only when it really found more
                if search.as_ref().map_or(true, |old| s.total > old.total) {
                    dropped = cands[used_n..].iter().map(|m| m.line.text.clone()).collect();
                    search = Some(s);
                }
                if enough || round == 1 {
                    break;
                }
                used_n = 2;
            }
            Err(e) => {
                if search.is_none() {
                    res.note = e;
                    return dropped;
                }
                break;
            }
        }
    }
    let Some(s) = search else { return dropped };
    res.total = s.total;
    res.url = Some(trade::Trade::search_url(league, &s.id));
    match trade.fetch(&s, 30) {
        Ok(raw) => {
            let mut l: Vec<Listing> = raw.iter().filter_map(|v| listing_from(v, ninja)).collect();
            l.sort_by(|a, b| a.exalted.partial_cmp(&b.exalted).unwrap_or(std::cmp::Ordering::Equal));
            res.estimate = estimate(&mut l);
            res.icons = crate::icons::for_ids(l.iter().map(|x| x.currency.as_str()));
            if res.item_icon.is_none() {
                res.item_icon = raw.iter().find_map(|v| v["item"]["icon"].as_str().map(String::from));
            }
            res.listings = l;
        }
        Err(e) => res.note = e,
    }
    if !dropped.is_empty() && res.note.is_empty() {
        res.note = format!("Few comparable items, left out: {}", dropped.join(", "));
    }
    dropped
}

#[derive(Debug, Clone, Serialize)]
pub struct ModWeight {
    pub text: String,
    pub impact: Option<f64>,
    pub without: Option<f64>,
    pub total_without: u64,
}

/// Leave-one-out test: price of the same item without each modifier.
pub fn weigh_mods(item: &Item, base_fair: f64, trade: &trade::Trade, ninja: &Ninja, league: &str, mut progress: impl FnMut(&ModWeight)) {
    let matched = stats::match_item(item);
    let mut cands: Vec<&MatchedMod> = matched
        .iter()
        .filter(|m| matches!(m.line.kind, ModKind::Explicit | ModKind::Fractured | ModKind::Desecrated | ModKind::Crafted))
        .filter(|m| m.stat_id.is_some() && m.value.is_some())
        .collect();
    if item.rarity == "Unique" {
        // Uniques: what does this exact roll (or better) cost compared with any roll?
        cands.retain(|m| m.line.ranges.iter().flatten().any(|(a, b)| a != b));
        cands.truncate(4);
        for m in cands {
            let mut w = ModWeight { text: m.line.text.clone(), impact: None, without: None, total_without: 0 };
            let mut q = build_query(item, &[m]);
            if let (Some(v), Some(f)) = (m.value, q["query"]["stats"][0]["filters"].get_mut(0)) {
                f["value"] = if v >= 0.0 { json!({"min": v.floor()}) } else { json!({"max": v.ceil()}) };
            }
            if let Ok(s) = trade.search(league, &q) {
                w.total_without = s.total;
                if let Ok(raw) = trade.fetch(&s, 20) {
                    let mut l: Vec<Listing> = raw.iter().filter_map(|v| listing_from(v, ninja)).collect();
                    l.sort_by(|a, b| a.exalted.partial_cmp(&b.exalted).unwrap_or(std::cmp::Ordering::Equal));
                    if let Some(e) = estimate(&mut l) {
                        w.without = Some(e.fair);
                        w.impact = Some((e.fair - base_fair).max(0.0));
                    }
                }
            }
            progress(&w);
        }
        return;
    }
    cands.sort_by(|a, b| importance(b).partial_cmp(&importance(a)).unwrap_or(std::cmp::Ordering::Equal));
    // same set as the price search, so "without this modifier" compares like with like
    cands.truncate(4);
    for i in 0..cands.len() {
        let others: Vec<&MatchedMod> = cands.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, m)| *m).collect();
        let mut w = ModWeight { text: cands[i].line.text.clone(), impact: None, without: None, total_without: 0 };
        if let Ok(s) = trade.search(league, &build_query(item, &others)) {
            w.total_without = s.total;
            if let Ok(raw) = trade.fetch(&s, 20) {
                let mut l: Vec<Listing> = raw.iter().filter_map(|v| listing_from(v, ninja)).collect();
                l.sort_by(|a, b| a.exalted.partial_cmp(&b.exalted).unwrap_or(std::cmp::Ordering::Equal));
                if let Some(e) = estimate(&mut l) {
                    w.without = Some(e.fair);
                    w.impact = Some((base_fair - e.fair).max(0.0));
                }
            }
        }
        progress(&w);
    }
}

/// The exact search the live trade search would send for this item (for checking the format)
pub fn query_json(item: &Item) -> Value {
    let matched = stats::match_item(item);
    let c: Vec<&MatchedMod> = matched.iter().filter(|m| m.stat_id.is_some() && m.value.is_some() && m.line.kind != ModKind::Implicit).collect();
    build_query(item, &c)
}

/// Overall roll quality 0..100 over the rated explicit modifiers (tier 70 %, roll 30 %)
pub fn roll_score(mods: &[ModInfo]) -> Option<f64> {
    let v: Vec<f64> = mods
        .iter()
        .filter(|m| !matches!(m.kind, ModKind::Implicit | ModKind::Rune | ModKind::Enchant))
        .filter(|m| m.tier.is_some() || m.roll_pct.is_some())
        .map(|m| {
            let tq = match (m.tier, m.tier_count) {
                (Some(t), Some(c)) if c > 1 => 1.0 - (t as f64 - 1.0) / (c as f64 - 1.0),
                (Some(t), _) => (1.0 - (t as f64 - 1.0) / 7.0).max(0.0),
                _ => 0.5,
            };
            let rq = m.roll_pct.unwrap_or(50.0) / 100.0;
            (tq * 0.7 + rq * 0.3) * 100.0
        })
        .collect();
    if v.is_empty() { None } else { Some(v.iter().sum::<f64>() / v.len() as f64) }
}

pub fn price_check(item: Item, ninja: &mut Ninja, league: &str, trade: Option<&trade::Trade>) -> PriceResult {
    let div_in_ex = ninja.div_in_ex;
    let mut res = PriceResult {
        kind: "eval".into(),
        item: item.clone(),
        mods: vec![],
        estimate: None,
        listings: vec![],
        total: 0,
        url: None,
        div_in_ex,
        ninja: None,
        note: String::new(),
        league: league.to_string(),
        summary: None,
        icons: crate::icons::for_ids(std::iter::empty()),
        item_icon: crate::icons::by_name(&item.base_type).map(|i| i.url),
        score: None,
        history: vec![],
    };

    // Stackables: exchange price
    if is_stackable(&item) || item.rarity == "Normal" {
        if let Some(p) = ninja.lookup(&item.base_type).or_else(|| ninja.lookup(&item.name)) {
            res.kind = "ninja".into();
            res.history = crate::history::series(league, &p.name);
            res.ninja = Some(p.clone());
            return res;
        }
    }
    // Uniques: poe.ninja unique prices
    if item.rarity == "Unique" {
        if let Some(p) = ninja.unique(&item.name, &item.base_type, item.corrupted) {
            res.kind = "unique".into();
            if res.item_icon.is_none() {
                res.item_icon = p.icon.clone();
            }
            let key = if p.corrupted { format!("{} (corrupted)", p.name) } else { p.name.clone() };
            res.history = crate::history::series(league, &key);
            res.ninja = Some(p.clone());
        } else {
            res.note = "poe.ninja has no price for this unique yet.".into();
        }
    }

    if ninja.prices.is_empty() {
        res.note = "poe.ninja could not be reached, so prices are missing right now.".into();
    }
    let matched = stats::match_item(&item);
    let mut candidates: Vec<&MatchedMod> = matched
        .iter()
        .filter(|m| matches!(m.line.kind, ModKind::Explicit | ModKind::Fractured | ModKind::Desecrated | ModKind::Crafted))
        .filter(|m| m.stat_id.is_some() && m.value.is_some())
        .collect();
    if item.rarity == "Unique" {
        candidates.clear();
    }
    candidates.sort_by(|a, b| importance(b).partial_cmp(&importance(a)).unwrap_or(std::cmp::Ordering::Equal));
    // link to the same search on the official trade site (opened in the browser by the user)
    res.url = Some(crate::trade::site_link(league, &build_query(&item, &candidates)));
    let mut dropped: Vec<String> = Vec::new();
    if let Some(t) = trade {
        if item.rarity != "Normal" {
            dropped = live_search(&item, &candidates, t, ninja, league, &mut res);
        }
    }

    let base = base_type(&item);
    res.mods = matched
        .iter()
        .map(|m| {
            let ti = if m.line.mod_name.is_empty() { None } else { crate::tiers::tier_info(&base, &m.line.mod_name, &m.line.affix, item.item_level) };
            let range = m.line.ranges.iter().flatten().next().map(|(a, b)| format!("{}–{}", fmt_num(*a), fmt_num(*b)));
            ModInfo {
                text: m.line.text.clone(),
                kind: m.line.kind,
                affix: m.line.affix.clone(),
                tier: m.line.tier,
                roll_pct: m.line.roll_pct,
                searched: candidates.iter().any(|u| std::ptr::eq(*u, m)),
                dropped: dropped.contains(&m.line.text),
                matched: m.stat_id.is_some(),
                tier_count: ti.as_ref().map(|t| t.tier_count),
                best_at_ilvl: ti.and_then(|t| t.best_at_ilvl),
                range,
            }
        })
        .collect();
    res.score = roll_score(&res.mods);
    if matches!(item.rarity.as_str(), "Rare" | "Magic") && item.advanced {
        let max = if item.rarity == "Rare" { 3 } else { 1 };
        let pre = item.mods.iter().filter(|m| m.affix == "prefix" && m.kind != ModKind::Implicit).map(|m| &m.mod_name).collect::<std::collections::HashSet<_>>().len() as i32;
        let suf = item.mods.iter().filter(|m| m.affix == "suffix" && m.kind != ModKind::Implicit).map(|m| &m.mod_name).collect::<std::collections::HashSet<_>>().len() as i32;
        let names: Vec<String> = item.mods.iter().map(|m| m.mod_name.clone()).collect();
        let mut possible = if !item.corrupted { crate::tiers::possible_mods(&base, item.item_level.unwrap_or(1), &names) } else { vec![] };
        possible.retain(|p| (p.affix == "prefix" && pre < max) || (p.affix == "suffix" && suf < max));
        possible.truncate(6);
        res.summary = Some(Summary { open_prefix: (max - pre).max(0), open_suffix: (max - suf).max(0), possible });
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(p: f64, acc: &str, age: f64) -> Listing {
        Listing { exalted: p, amount: p, currency: "exalted".into(), account: acc.into(), age_hours: age, kept: true, reason: String::new() }
    }

    #[test]
    fn removes_bait_and_duplicates() {
        let mut v = vec![l(1.0, "bait", 1.0), l(20.0, "a", 2.0), l(21.0, "a", 2.0), l(22.0, "b", 5.0), l(25.0, "c", 1.0), l(26.0, "d", 1.0), l(30.0, "e", 3.0)];
        let e = estimate(&mut v).unwrap();
        assert!(!v[0].kept);
        assert!(!v[2].kept);
        assert!(e.fast >= 20.0 && e.fair <= 26.0, "{e:?}");
    }

    #[test]
    fn estimate_edge_cases() {
        assert!(estimate(&mut []).is_none());
        let mut one = vec![l(5.0, "a", 0.0)];
        assert_eq!(estimate(&mut one).unwrap().n, 1);
        let mut weird = vec![l(0.0, "a", 0.0), l(f64::NAN, "b", 1.0), l(1e12, "c", 9e9)];
        let _ = estimate(&mut weird);
    }

    /// With live search off (None) a check makes no request to GGG and still rates the item.
    #[test]
    fn offline_check_rates_without_network() {
        let it = crate::parser::parse("Item Class: Rings\nRarity: Rare\nStorm Loop\nSapphire Ring\n--------\nItem Level: 66\n--------\n{ Prefix Modifier \"Glowing\" (Tier: 5) — Life }\n+68(60-69) to maximum Life\n").unwrap();
        let mut n = Ninja::new("Standard");
        n.mark_tried_for_test();
        let r = price_check(it, &mut n, "Standard", None);
        assert_eq!(r.kind, "eval");
        assert!(r.estimate.is_none() && r.listings.is_empty());
        assert!(r.score.is_some());
        assert!(r.url.unwrap().starts_with("https://www.pathofexile.com/trade2/search/"));
    }

    #[test]
    fn magic_base() {
        let it = Item { rarity: "Magic".into(), base_type: "Glowing Sapphire Ring of the Fox".into(), ..Default::default() };
        assert_eq!(base_type(&it), "Sapphire Ring");
    }
}
