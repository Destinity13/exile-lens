//! Modifier tier tables (from the game data export, data/modtiers.json.gz):
//! how many tiers a modifier family has on a base, the best tier reachable at an item level, and
//! which families can still roll (for the crafting advice).

use flate2::read::GzDecoder;
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;

#[derive(Deserialize)]
struct Mod {
    n: String,
    l: u32,
    w: Vec<(String, i64)>,
    t: String,
    g: String,
}

#[derive(Deserialize)]
struct Base {
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct Data {
    families: HashMap<String, Vec<Mod>>,
    bases: HashMap<String, Base>,
}

static DATA: Lazy<Data> = Lazy::new(|| {
    let mut s = String::new();
    GzDecoder::new(&include_bytes!("../data/modtiers.json.gz")[..]).read_to_string(&mut s).expect("modtiers");
    serde_json::from_str(&s).expect("modtiers json")
});

/// PoE spawn rule: the first tag in the mod's list that the item has decides the weight.
fn weight(m: &Mod, tags: &[String]) -> i64 {
    for (t, w) in &m.w {
        if tags.iter().any(|x| x == t) {
            return *w;
        }
    }
    0
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TierInfo {
    pub tier_count: u32,
    /// best tier that can roll at this item level (1 = best overall)
    pub best_at_ilvl: Option<u32>,
}

fn rolling_mods<'a>(fam: &'a [Mod], tags: &[String]) -> Vec<&'a Mod> {
    let mut v: Vec<&Mod> = fam.iter().filter(|m| weight(m, tags) > 0).collect();
    v.sort_by(|a, b| b.l.cmp(&a.l)); // highest level first = tier 1
    v
}

pub fn tier_info(base: &str, mod_name: &str, affix: &str, ilvl: Option<u32>) -> Option<TierInfo> {
    let d = &*DATA;
    let tags = &d.bases.get(base)?.tags;
    for fam in d.families.values() {
        let list = rolling_mods(fam, tags);
        if list.iter().any(|m| m.n == mod_name && (affix.is_empty() || m.g == affix)) {
            let best = ilvl.and_then(|il| list.iter().position(|m| m.l <= il).map(|p| p as u32 + 1));
            return Some(TierInfo { tier_count: list.len() as u32, best_at_ilvl: best });
        }
    }
    None
}

#[derive(Debug, Clone, Serialize)]
pub struct Possible {
    pub text: String,
    pub affix: String,
    pub best_tier_text: String,
    pub weight: i64,
}

/// Families that can still roll on this base at this item level and are not on the item yet.
pub fn possible_mods(base: &str, ilvl: u32, present_names: &[String]) -> Vec<Possible> {
    let d = &*DATA;
    let Some(b) = d.bases.get(base) else { return vec![] };
    let mut out = Vec::new();
    for fam in d.families.values() {
        let list = rolling_mods(fam, &b.tags);
        if list.is_empty() || list.iter().any(|m| present_names.contains(&m.n)) {
            continue;
        }
        if let Some(top) = list.iter().find(|m| m.l <= ilvl) {
            let w: i64 = list.iter().filter(|m| m.l <= ilvl).map(|m| weight(m, &b.tags)).sum();
            out.push(Possible { text: clean(&top.t), affix: top.g.clone(), best_tier_text: top.n.clone(), weight: w });
        }
    }
    out.sort_by(|a, b| b.weight.cmp(&a.weight));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_life_tiers() {
        let t = tier_info("Sapphire Ring", "Hale", "prefix", Some(40)).unwrap();
        assert_eq!(t.tier_count, 8, "{t:?}");
        assert_eq!(t.best_at_ilvl, Some(3)); // levels 54,46,38 -> at ilvl 40 the best reachable is tier 3
    }
}

/// Game data marks keywords as [Key|Shown text] or [Text]; keep only what the game shows.
pub fn clean(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        out.push_str(&rest[..a]);
        match rest[a..].find(']') {
            Some(b) => {
                let inner = &rest[a + 1..a + b];
                out.push_str(inner.rsplit('|').next().unwrap_or(inner));
                rest = &rest[a + b + 1..];
            }
            None => {
                out.push_str(&rest[a..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod clean_tests {
    #[test]
    fn strips_markup() {
        assert_eq!(super::clean("Adds 4 to [Lightning] damage to [Attack|Attacks]"), "Adds 4 to Lightning damage to Attacks");
        assert_eq!(super::clean("broken [x"), "broken [x");
    }
}
