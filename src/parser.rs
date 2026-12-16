//! Parses the item text PoE2 puts on the clipboard (Ctrl+C or the advanced Ctrl+Alt+C form).
//!
//! Advanced form example:
//!   Item Class: Rings
//!   Rarity: Rare
//!   Storm Loop
//!   Sapphire Ring
//!   --------
//!   Item Level: 66
//!   --------
//!   { Implicit Modifier }
//!   +24(20-30)% to Cold Resistance (implicit)
//!   --------
//!   { Prefix Modifier "Glowing" (Tier: 5) — Life }
//!   +68(60-69) to maximum Life

use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModKind {
    Implicit,
    Explicit,
    Fractured,
    Desecrated,
    Rune,
    Enchant,
    Crafted,
    Unique,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModLine {
    /// Line as shown in game, ranges removed: "+68 to maximum Life"
    pub text: String,
    /// Same line with every number replaced by '#': "+# to maximum Life"
    pub template: String,
    /// Rolled values in order of appearance
    pub values: Vec<f64>,
    /// Roll range per value (only in the advanced text)
    pub ranges: Vec<Option<(f64, f64)>>,
    pub kind: ModKind,
    /// "prefix" / "suffix" / "" (advanced text only)
    pub affix: String,
    pub mod_name: String,
    pub tier: Option<u32>,
    pub tags: Vec<String>,
    /// How good the roll is inside its range, 0..100 (average over values that have a range)
    pub roll_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Item {
    pub item_class: String,
    pub rarity: String,
    pub name: String,
    pub base_type: String,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub stack_size: Option<u32>,
    pub corrupted: bool,
    pub unidentified: bool,
    pub sockets: Option<u32>,
    pub gem_level: Option<u32>,
    pub area_level: Option<u32>,
    pub waystone_tier: Option<u32>,
    /// map stats like "Item Quantity" -> 24
    pub map_stats: Vec<(String, f64)>,
    pub mods: Vec<ModLine>,
    pub advanced: bool,
    pub raw: String,
}

static NUM: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?P<v>[+-]?\d+(?:\.\d+)?)(?:\((?P<lo>-?\d+(?:\.\d+)?)-(?P<hi>-?\d+(?:\.\d+)?)\))?").unwrap());
static HEADER: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"^\{\s*(?P<kind>[A-Za-z ]*?)\s*(?:Modifier)?\s*(?:"(?P<name>[^"]*)")?\s*(?:\(Tier:\s*(?P<tier>\d+)\))?\s*(?:[—–-]\s*(?P<tags>[^}]*))?\}\s*$"#).unwrap()
});
static SUFFIX_TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s*\((implicit|fractured|desecrated|rune|enchant|crafted|augmented|local)\)\s*$").unwrap());

pub fn parse(text: &str) -> Option<Item> {
    let text = text.replace('\r', "");
    if !text.contains("Rarity:") {
        return None;
    }
    let sections: Vec<Vec<&str>> = text
        .split("--------")
        .map(|s| s.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>())
        .filter(|s: &Vec<&str>| !s.is_empty())
        .collect();
    let mut item = Item { raw: text.clone(), advanced: text.contains("{ "), ..Default::default() };

    // Header section: Item Class, Rarity, name lines
    let head = sections.first()?;
    let mut names = Vec::new();
    for l in head {
        if let Some(v) = l.strip_prefix("Item Class:") {
            item.item_class = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("Rarity:") {
            item.rarity = v.trim().to_string();
        } else {
            names.push(l.to_string());
        }
    }
    match names.len() {
        0 => {}
        1 => {
            item.base_type = names[0].clone();
            item.name = names[0].clone();
        }
        _ => {
            item.name = names[0].clone();
            item.base_type = names[1].clone();
        }
    }

    let mut current: Option<(ModKind, String, String, Option<u32>, Vec<String>)> = None;
    for sec in sections.iter().skip(1) {
        for l in sec {
            if let Some(v) = l.strip_prefix("Item Level:") {
                item.item_level = v.trim().parse().ok();
                continue;
            }
            if let Some(v) = l.strip_prefix("Quality:") {
                item.quality = first_int(v);
                continue;
            }
            if let Some(v) = l.strip_prefix("Stack Size:") {
                item.stack_size = first_int(v);
                continue;
            }
            if let Some(v) = l.strip_prefix("Waystone Tier:") {
                item.waystone_tier = first_int(v);
                continue;
            }
            if item.item_class.contains("Waystone") || item.item_class.contains("Tablet") {
                let stat = ["Item Quantity:", "Item Rarity:", "Monster Pack Size:", "Waystone Drop Chance:", "Rare Monsters:", "Magic Monsters:", "Revives Available:"]
                    .iter()
                    .find(|p| l.starts_with(**p));
                if let Some(p) = stat {
                    let n: String = l[p.len()..].chars().filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
                    if let Ok(v) = n.parse::<f64>() {
                        item.map_stats.push((p.trim_end_matches(':').to_string(), v));
                    }
                    continue;
                }
            }
            if let Some(v) = l.strip_prefix("Area Level:") {
                item.area_level = first_int(v);
                continue;
            }
            if let Some(v) = l.strip_prefix("Sockets:") {
                item.sockets = Some(v.split_whitespace().count() as u32);
                continue;
            }
            if l.starts_with("Level:") && item.item_class.contains("Gem") {
                item.gem_level = first_int(l);
                continue;
            }
            if *l == "Corrupted" {
                item.corrupted = true;
                continue;
            }
            if *l == "Unidentified" {
                item.unidentified = true;
                continue;
            }
            if l.starts_with('{') {
                current = parse_header(l);
                continue;
            }
            if is_noise(l) {
                current = None;
                continue;
            }
            // A modifier line: either below an advanced header or a plain line with a known suffix tag
            let tagged = SUFFIX_TAG.captures(l).map(|c| c[1].to_string());
            if current.is_some() || tagged.is_some() || looks_like_mod(l, &item) {
                let (kind, affix, name, tier, tags) = match &current {
                    Some(c) => c.clone(),
                    None => (kind_from_tag(tagged.as_deref(), &item), String::new(), String::new(), None, vec![]),
                };
                let kind = match tagged.as_deref() {
                    Some("fractured") => ModKind::Fractured,
                    Some("desecrated") => ModKind::Desecrated,
                    Some("rune") | Some("augmented") => ModKind::Rune,
                    Some("enchant") => ModKind::Enchant,
                    Some("implicit") => ModKind::Implicit,
                    _ => kind,
                };
                if let Some(m) = parse_mod_line(l, kind, &affix, &name, tier, &tags) {
                    item.mods.push(m);
                }
            }
        }
        current = None;
    }
    Some(item)
}

fn first_int(s: &str) -> Option<u32> {
    s.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

fn parse_header(l: &str) -> Option<(ModKind, String, String, Option<u32>, Vec<String>)> {
    let c = HEADER.captures(l)?;
    let k = c.name("kind").map(|m| m.as_str().to_lowercase()).unwrap_or_default();
    let kind = if k.contains("implicit") {
        ModKind::Implicit
    } else if k.contains("fractured") {
        ModKind::Fractured
    } else if k.contains("desecrated") {
        ModKind::Desecrated
    } else if k.contains("unique") {
        ModKind::Unique
    } else if k.contains("crafted") {
        ModKind::Crafted
    } else if k.contains("rune") || k.contains("augment") {
        ModKind::Rune
    } else {
        ModKind::Explicit
    };
    let affix = if k.contains("prefix") {
        "prefix"
    } else if k.contains("suffix") {
        "suffix"
    } else {
        ""
    };
    let tags = c
        .name("tags")
        .map(|m| m.as_str().split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect())
        .unwrap_or_default();
    Some((
        kind,
        affix.to_string(),
        c.name("name").map(|m| m.as_str().to_string()).unwrap_or_default(),
        c.name("tier").and_then(|m| m.as_str().parse().ok()),
        tags,
    ))
}

fn kind_from_tag(tag: Option<&str>, item: &Item) -> ModKind {
    match tag {
        Some("implicit") => ModKind::Implicit,
        Some("fractured") => ModKind::Fractured,
        Some("desecrated") => ModKind::Desecrated,
        Some("rune") | Some("augmented") => ModKind::Rune,
        Some("enchant") => ModKind::Enchant,
        Some("crafted") => ModKind::Crafted,
        _ if item.rarity == "Unique" => ModKind::Unique,
        _ => ModKind::Explicit,
    }
}

/// Lines in item text that are never modifiers.
fn is_noise(l: &str) -> bool {
    const P: &[&str] = &[
        "Requires", "Requirements", "Level:", "Str:", "Dex:", "Int:", "Item Level", "Quality", "Armour:", "Evasion Rating:",
        "Energy Shield:", "Spirit:", "Block chance:", "Physical Damage:", "Elemental Damage:", "Fire Damage:", "Cold Damage:",
        "Lightning Damage:", "Chaos Damage:", "Critical Hit Chance:", "Attacks per Second:", "Reload Time:", "Weapon Range:",
        "Charm Slots:", "Note:", "Waystone Tier:", "Item Quantity:", "Item Rarity:", "Monster Pack Size:", "Waystone Drop Chance:", "Rare Monsters:", "Magic Monsters:", "Revives Available:", "Sockets:", "Stack Size:", "Waystone Tier:", "Area Level:", "Lasts", "Consumes", "Currently has",
        "Place into", "Right click", "Right-click", "Can be used", "Shift click", "Travel to", "Charges:", "Recovers",
        "Limit:", "Radius:", "Grants Skill:", "Mirrored", "Split", "Unmodifiable", "Experience:",
    ];
    P.iter().any(|p| l.starts_with(p))
}

fn looks_like_mod(l: &str, item: &Item) -> bool {
    // Plain Ctrl+C text: a line with a number is most likely a modifier on magic/rare/unique gear.
    matches!(item.rarity.as_str(), "Magic" | "Rare" | "Unique") && l.chars().any(|c| c.is_ascii_digit())
}

pub fn parse_mod_line(l: &str, kind: ModKind, affix: &str, name: &str, tier: Option<u32>, tags: &[String]) -> Option<ModLine> {
    let line = SUFFIX_TAG.replace(l, "").to_string();
    let mut values = Vec::new();
    let mut ranges = Vec::new();
    let mut text = String::new();
    let mut template = String::new();
    let mut last = 0;
    for c in NUM.captures_iter(&line) {
        let m = c.get(0).unwrap();
        text.push_str(&line[last..m.start()]);
        template.push_str(&line[last..m.start()]);
        let v = c.name("v").unwrap().as_str();
        let sign = if v.starts_with('+') {
            "+"
        } else if v.starts_with('-') {
            "-"
        } else {
            ""
        };
        text.push_str(v);
        template.push_str(sign);
        template.push('#');
        let val: f64 = v.trim_start_matches('+').parse().ok()?;
        values.push(val.abs());
        ranges.push(match (c.name("lo"), c.name("hi")) {
            (Some(lo), Some(hi)) => {
                let (a, b) = (lo.as_str().parse::<f64>().ok()?, hi.as_str().parse::<f64>().ok()?);
                Some((a.abs().min(b.abs()), a.abs().max(b.abs())))
            }
            _ => None,
        });
        last = m.end();
    }
    text.push_str(&line[last..]);
    template.push_str(&line[last..]);
    let text = text.trim().to_string();
    if text.is_empty() {
        return None;
    }
    let pcts: Vec<f64> = values
        .iter()
        .zip(&ranges)
        .filter_map(|(v, r)| r.map(|(lo, hi)| if hi > lo { ((v - lo) / (hi - lo) * 100.0).clamp(0.0, 100.0) } else { 100.0 }))
        .collect();
    let roll_pct = if pcts.is_empty() { None } else { Some(pcts.iter().sum::<f64>() / pcts.len() as f64) };
    Some(ModLine {
        text,
        template: template.trim().to_string(),
        values,
        ranges,
        kind,
        affix: affix.to_string(),
        mod_name: name.to_string(),
        tier,
        tags: tags.to_vec(),
        roll_pct,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const RING: &str = "Item Class: Rings\nRarity: Rare\nStorm Loop\nSapphire Ring\n--------\nRequires: Level 48\n--------\nItem Level: 66\n--------\n{ Implicit Modifier }\n+24(20-30)% to Cold Resistance (implicit)\n--------\n{ Prefix Modifier \"Glowing\" (Tier: 5) — Life }\n+68(60-69) to maximum Life\n{ Suffix Modifier \"of the Kaleidoscope\" (Tier: 3) — Elemental, Fire, Cold, Lightning, Resistance }\n+11(10-12)% to all Elemental Resistances\n";

    #[test]
    fn advanced_ring() {
        let it = parse(RING).unwrap();
        assert_eq!(it.rarity, "Rare");
        assert_eq!(it.base_type, "Sapphire Ring");
        assert_eq!(it.item_level, Some(66));
        assert_eq!(it.mods.len(), 3);
        assert_eq!(it.mods[0].kind, ModKind::Implicit);
        assert_eq!(it.mods[0].template, "+#% to Cold Resistance");
        assert_eq!(it.mods[1].tier, Some(5));
        assert_eq!(it.mods[1].affix, "prefix");
        assert_eq!(it.mods[1].values, vec![68.0]);
        assert!((it.mods[1].roll_pct.unwrap() - 88.9).abs() < 0.2);
        assert_eq!(it.mods[2].template, "+#% to all Elemental Resistances");
    }

    /// Whatever lands on the clipboard, the reader must never crash.
    #[test]
    fn garbage_never_panics() {
        let samples = [
            "", "Rarity:", "Rarity: Rare", "Rarity: Rare\n--------\n--------", "Item Class: \nRarity: \n\n\n--------\n{ }\n+(-)% (implicit)",
            "Rarity: Rare\nX\nY\n--------\n{ Prefix Modifier \"\" (Tier: 99999999999999) — }\n+9999999999999999999999(1-0) to ä ö ü 日本語",
            "Rarity: Unique\nA\n--------\nItem Level: abc\nQuality: +%\nSockets: \nStack Size: /\n{ { { } } }\n-(--)",
            "Rarity: Currency\nDivine Orb\n--------\nStack Size: 7/10",
            "Item Class: Waystones\nRarity: Rare\nA\nWaystone (Tier 15)\n--------\nWaystone Tier: x\nItem Quantity: +%\nRevives Available: ",
        ];
        for s in samples {
            if let Some(it) = parse(s) {
                let _ = crate::stats::match_item(&it);
                let _ = crate::pricing::query_json(&it);
                let _ = crate::pricing::base_type(&it);
            }
        }
        // every prefix of a real item (cut-off clipboard text)
        let full = RING;
        for i in 0..full.len() {
            if full.is_char_boundary(i) {
                if let Some(it) = parse(&full[..i]) {
                    let _ = crate::pricing::query_json(&it);
                }
            }
        }
    }

    #[test]
    fn plain_text() {
        let t = "Item Class: Rings\nRarity: Rare\nStorm Loop\nSapphire Ring\n--------\nItem Level: 66\n--------\n+24% to Cold Resistance (implicit)\n--------\n+68 to maximum Life\nAdds 3 to 7 Physical Damage to Attacks\n";
        let it = parse(t).unwrap();
        assert_eq!(it.mods.len(), 3);
        assert_eq!(it.mods[2].template, "Adds # to # Physical Damage to Attacks");
        assert_eq!(it.mods[2].values, vec![3.0, 7.0]);
    }
}
