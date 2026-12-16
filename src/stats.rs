//! Maps parsed modifier lines to trade stat ids (bundled data/trade2_stats.json), used only to
//! build the link to the official trade website. Exile Lens makes no calls to GGG's APIs.

use crate::parser::{Item, ModKind, ModLine};
use once_cell::sync::OnceCell;
use serde::Serialize;
use std::collections::HashMap;

static BUNDLED: &str = include_str!("../data/trade2_stats.json");
static DB: OnceCell<StatDb> = OnceCell::new();

pub struct StatDb {
    /// (category, normalized text) -> stat id
    by_key: HashMap<(String, String), String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchedMod {
    pub line: ModLine,
    pub stat_id: Option<String>,
    /// Value used for the trade search (average of the rolled values, signed for "reduced")
    pub value: Option<f64>,
}

fn db() -> &'static StatDb {
    DB.get_or_init(|| StatDb::from_json(BUNDLED).expect("bundled stats"))
}

pub fn normalize(t: &str) -> String {
    let mut s = t.to_lowercase();
    s = s.replace("+#", "#").replace("-#", "#");
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s
}

impl StatDb {
    fn from_json(src: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(src).ok()?;
        let mut by_key = HashMap::new();
        for g in v["result"].as_array()? {
            let cat = g["id"].as_str()?.to_string();
            for e in g["entries"].as_array()? {
                let (Some(id), Some(text)) = (e["id"].as_str(), e["text"].as_str()) else { continue };
                // Multi-line stats come joined with \n; index the full text and each line on its own
                let key = normalize(&text.replace('\n', " "));
                by_key.entry((cat.clone(), key)).or_insert_with(|| id.to_string());
            }
        }
        Some(StatDb { by_key })
    }

    fn lookup(&self, cat: &str, key: &str) -> Option<&String> {
        self.by_key.get(&(cat.to_string(), key.to_string()))
    }
}

fn category(kind: ModKind) -> &'static str {
    match kind {
        ModKind::Implicit => "implicit",
        ModKind::Fractured => "fractured",
        ModKind::Desecrated => "desecrated",
        ModKind::Rune => "rune",
        ModKind::Enchant => "enchant",
        ModKind::Crafted => "crafted",
        ModKind::Explicit | ModKind::Unique => "explicit",
    }
}

pub fn is_local_class(item_class: &str) -> bool {
    let c = item_class.to_lowercase();
    const LOCAL: &[&str] = &[
        "body armour", "helmet", "gloves", "boots", "shield", "buckler", "focus", "bow", "crossbow", "quarterstaff", "staff",
        "mace", "sword", "axe", "dagger", "claw", "spear", "flail", "sceptre", "wand", "talisman",
    ];
    LOCAL.iter().any(|k| c.contains(k))
}

pub fn match_mod(line: &ModLine, item: &Item) -> MatchedMod {
    let d = db();
    let cat = category(line.kind);
    let key = normalize(&line.template);
    let local = is_local_class(&item.item_class);
    let avg = if line.values.is_empty() { None } else { Some(line.values.iter().sum::<f64>() / line.values.len() as f64) };

    let mut tries: Vec<(String, f64)> = Vec::new();
    if local {
        tries.push((format!("{key} (local)"), 1.0));
        // Local weapon damage: "adds # to # physical damage to attacks" is "adds # to # physical damage" on weapons
        if let Some(k) = key.strip_suffix(" to attacks") {
            tries.push((k.to_string(), 1.0));
        }
    }
    tries.push((key.clone(), 1.0));
    // "reduced" is searched as negative "increased" (and "less" as negative "more")
    if key.contains("reduced") {
        tries.push((key.replace("reduced", "increased"), -1.0));
    }
    if key.contains("less") {
        tries.push((key.replace("less", "more"), -1.0));
    }
    if key.contains("increased") {
        tries.push((key.replace("increased", "reduced"), -1.0));
    }
    for (k, sign) in &tries {
        for c in [cat, "explicit"] {
            if let Some(id) = d.lookup(c, k) {
                return MatchedMod { line: line.clone(), stat_id: Some(id.clone()), value: avg.map(|v| v * sign) };
            }
        }
    }
    MatchedMod { line: line.clone(), stat_id: None, value: avg }
}

pub fn match_item(item: &Item) -> Vec<MatchedMod> {
    item.mods.iter().map(|m| match_mod(m, item)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    #[test]
    fn ring_mods_match() {
        let t = "Item Class: Rings\nRarity: Rare\nStorm Loop\nSapphire Ring\n--------\nItem Level: 66\n--------\n{ Implicit Modifier }\n+24(20-30)% to Cold Resistance (implicit)\n--------\n{ Prefix Modifier \"Glowing\" (Tier: 5) — Life }\n+68(60-69) to maximum Life\n{ Suffix Modifier \"of the Kaleidoscope\" (Tier: 3) }\n+11(10-12)% to all Elemental Resistances\n";
        let it = parse(t).unwrap();
        let m = match_item(&it);
        assert!(m.iter().all(|x| x.stat_id.is_some()), "{:?}", m.iter().map(|x| (&x.line.template, &x.stat_id)).collect::<Vec<_>>());
        assert!(m[0].stat_id.as_ref().unwrap().starts_with("implicit."));
        assert_eq!(m[1].stat_id.as_deref(), Some("explicit.stat_3299347043"));
    }

    #[test]
    fn local_weapon_damage() {
        let t = "Item Class: Two Hand Maces\nRarity: Rare\nDoom Smash\nTemple Maul\n--------\nItem Level: 80\n--------\nAdds 30 to 50 Physical Damage to Attacks\n120% increased Physical Damage\n";
        let it = parse(t).unwrap();
        let m = match_item(&it);
        assert_eq!(m[0].stat_id.as_deref(), Some("explicit.stat_1940865751"));
        assert_eq!(m[0].value, Some(40.0));
        assert!(m[1].stat_id.is_some());
    }
}
