//! Own long-term price history: every poe.ninja refresh (at most once per 50 minutes) is stored
//! locally, so the overlay can show how a value developed over weeks, not only the last 7 days.

use crate::ninja::NinjaPrice;
use std::collections::HashMap;
use std::path::PathBuf;

fn file(league: &str) -> PathBuf {
    let safe: String = league.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    crate::config::dir().join(format!("history_{safe}.json"))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// name -> [(unix time, value in divine)]
pub fn load(league: &str) -> HashMap<String, Vec<(u64, f64)>> {
    std::fs::read_to_string(file(league)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn record<'a>(league: &str, prices: impl Iterator<Item = &'a NinjaPrice>) {
    if league.is_empty() {
        return;
    }
    let mut h = load(league);
    let t = now();
    for p in prices {
        let key = if p.corrupted { format!("{} (corrupted)", p.name) } else { p.name.clone() };
        let v = h.entry(key).or_default();
        if v.last().map_or(true, |(lt, _)| t.saturating_sub(*lt) >= 50 * 60) {
            v.push((t, p.divine));
            if v.len() > 3000 {
                v.remove(0);
            }
        }
    }
    let _ = std::fs::create_dir_all(crate::config::dir());
    if let Ok(j) = serde_json::to_string(&h) {
        let _ = std::fs::write(file(league), j);
    }
}

pub fn series(league: &str, name: &str) -> Vec<(u64, f64)> {
    load(league).remove(name).unwrap_or_default()
}
