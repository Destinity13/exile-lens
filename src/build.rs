//! Build aware checks. A Path of Building code (from Mobalytics, poe.ninja, pobb.in and most
//! build sites) tells Exile Lens which items and rolls the build wants in every slot. The items
//! the player marks with "I wear this" are what a checked item is compared against.

use crate::parser::{self, Item};
use crate::stats::normalize;
use base64::Engine;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BuildItem {
    pub slot: String,
    pub name: String,
    pub base: String,
    pub rarity: String,
    /// modifier lines as shown in game, ranges resolved
    pub mods: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Build {
    pub class: String,
    pub ascendancy: String,
    pub level: u32,
    pub main_skill: String,
    pub items: Vec<BuildItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Store {
    build: Option<Build>,
    /// slot -> the item the player wears there
    worn: HashMap<String, Item>,
}

static STORE: Lazy<Mutex<Store>> = Lazy::new(|| Mutex::new(load()));

fn path() -> std::path::PathBuf {
    crate::config::dir().join("build.json")
}

fn load() -> Store {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(s: &Store) {
    let _ = std::fs::create_dir_all(crate::config::dir());
    if let Ok(j) = serde_json::to_string(s) {
        let _ = std::fs::write(path(), j);
    }
}

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- import

/// A PoB code is base64 (URL alphabet) of zlib-compressed XML. Text around the code (a label,
/// quotes, line breaks, invisible characters a website adds) is ignored.
pub fn decode_code(code: &str) -> Result<String, String> {
    static RUN: Lazy<Regex> = Lazy::new(|| Regex::new(r"[A-Za-z0-9+/_-]{100,}").unwrap());
    let mut candidates: Vec<String> = vec![code.chars().filter(|c| c.is_ascii_alphanumeric() || "+/-_".contains(*c)).collect()];
    candidates.extend(RUN.find_iter(code).map(|m| m.as_str().to_string()));
    candidates.sort_by_key(|c| std::cmp::Reverse(c.len()));
    candidates.dedup();
    for c in candidates {
        if let Some(xml) = decode_one(&c) {
            if xml.len() > 20_000_000 {
                return Err("Build is too large".into());
            }
            return Ok(xml);
        }
    }
    Err("This is not a Path of Building code".into())
}

fn decode_one(code: &str) -> Option<String> {
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    let lenient = GeneralPurpose::new(&base64::alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true));
    let clean: String = code.chars().map(|c| match c { '-' => '+', '_' => '/', c => c }).collect();
    let bytes = lenient.decode(clean.trim_end_matches('=')).ok()?;
    let mut xml = String::new();
    if flate2::read::ZlibDecoder::new(&bytes[..]).read_to_string(&mut xml).is_err() {
        xml.clear();
        flate2::read::DeflateDecoder::new(&bytes[..]).read_to_string(&mut xml).ok()?;
    }
    xml.contains("<PathOfBuilding").then_some(xml)
}

static RANGE_TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"\{range:([0-9.]+)\}").unwrap());
static ANY_TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"\{[^}]*\}").unwrap());
static RANGE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\((-?[0-9.]+)-(-?[0-9.]+)\)").unwrap());

/// One modifier line of a PoB item: drops {tags}, resolves "(60-69)" with the stored roll.
fn pob_mod_line(line: &str) -> Option<String> {
    let r: f64 = RANGE_TAG.captures(line).and_then(|c| c[1].parse().ok()).unwrap_or(0.5);
    let l = ANY_TAG.replace_all(line, "").trim().to_string();
    if l.is_empty() {
        return None;
    }
    let l = RANGE
        .replace_all(&l, |c: &regex::Captures| {
            let (a, b): (f64, f64) = (c[1].parse().unwrap_or(0.0), c[2].parse().unwrap_or(0.0));
            let v = a + (b - a) * r;
            if (a.fract() == 0.0) && (b.fract() == 0.0) { format!("{}", v.round() as i64) } else { format!("{:.2}", v).trim_end_matches('0').trim_end_matches('.').to_string() }
        })
        .to_string();
    Some(l)
}

const META: &[&str] = &[
    "Unique ID", "Item Level", "Quality", "Sockets", "LevelReq", "Implicits", "Rune", "Prefix", "Suffix", "Selected Variant", "Variant", "Has Alt Variant",
    "Catalyst", "CatalystQuality", "Talisman Tier", "Radius", "Limited to", "Requires", "Armour", "Evasion", "Energy Shield", "Ward", "Spirit", "Crafted",
    "League", "Source", "Upgrade", "Item Class", "Charm Slots", "BasePercentile", "ArmourBasePercentile", "EvasionBasePercentile", "EnergyShieldBasePercentile",
];

fn parse_pob_item(slot: &str, text: &str) -> Option<BuildItem> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let rarity = lines.iter().find_map(|l| l.strip_prefix("Rarity:")).map(|r| r.trim().to_lowercase())?;
    let start = lines.iter().position(|l| l.starts_with("Rarity:"))? + 1;
    let names = if matches!(rarity.as_str(), "rare" | "unique" | "relic") { 2 } else { 1 };
    let name = lines.get(start)?.to_string();
    let base = if names == 2 { lines.get(start + 1).map(|s| s.to_string()).unwrap_or_default() } else { name.clone() };
    let mut mods = Vec::new();
    for l in lines.iter().skip(start + names) {
        let key = l.split(':').next().unwrap_or("");
        if l.contains(':') && META.iter().any(|m| key.eq_ignore_ascii_case(m)) {
            continue;
        }
        if *l == "Corrupted" || *l == "Mirrored" || l.starts_with("--") {
            continue;
        }
        // rune bonuses ("Bonded: ...") only count with the right rune, so they are left out
        if let Some(m) = pob_mod_line(l) {
            if m.starts_with("Bonded:") || m.contains("Grants Skill") || m.starts_with("Allocates ") {
                continue;
            }
            if m.chars().any(|c| c.is_ascii_digit()) {
                mods.push(m);
            }
        }
    }
    let rarity = { let mut c = rarity.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
    Some(BuildItem { slot: slot.to_string(), name, base, rarity, mods })
}

pub fn parse_xml(xml: &str) -> Result<Build, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|_| "The build could not be read".to_string())?;
    let root = doc.root_element();
    let b = root.children().find(|n| n.has_tag_name("Build")).ok_or("The build could not be read")?;
    let mut build = Build {
        class: b.attribute("className").unwrap_or("").to_string(),
        ascendancy: b.attribute("ascendClassName").filter(|a| *a != "None").unwrap_or("").to_string(),
        level: b.attribute("level").and_then(|l| l.parse().ok()).unwrap_or(0),
        ..Default::default()
    };
    // main skill: the first gem of the main socket group
    if let Some(skills) = root.children().find(|n| n.has_tag_name("Skills")) {
        let main: usize = b.attribute("mainSocketGroup").and_then(|v| v.parse().ok()).unwrap_or(1);
        let groups: Vec<_> = skills.descendants().filter(|n| n.has_tag_name("Skill")).collect();
        if let Some(g) = groups.get(main.saturating_sub(1)).or(groups.first()) {
            build.main_skill = g.children().find(|n| n.has_tag_name("Gem")).and_then(|n| n.attribute("nameSpec")).unwrap_or("").to_string();
        }
    }
    let items = root.children().find(|n| n.has_tag_name("Items")).ok_or("This build has no items")?;
    let texts: HashMap<&str, String> = items.children().filter(|n| n.has_tag_name("Item")).filter_map(|n| Some((n.attribute("id")?, n.text().unwrap_or("").to_string()))).collect();
    let active = items.attribute("activeItemSet").unwrap_or("1");
    let set = items.children().filter(|n| n.has_tag_name("ItemSet")).find(|n| n.attribute("id") == Some(active)).or_else(|| items.children().find(|n| n.has_tag_name("ItemSet")));
    let slots: Vec<_> = match set { Some(s) => s.children().filter(|n| n.has_tag_name("Slot")).collect(), None => items.children().filter(|n| n.has_tag_name("Slot")).collect() };
    for s in slots {
        let (Some(slot), Some(id)) = (s.attribute("name"), s.attribute("itemId")) else { continue };
        if id == "0" || slot.contains("Swap") || slot.contains("Abyssal") {
            continue;
        }
        if let Some(it) = texts.get(id).and_then(|t| parse_pob_item(slot, t)) {
            build.items.push(it);
        }
    }
    if build.items.is_empty() {
        return Err("This build has no items".into());
    }
    Ok(build)
}

static POBBIN: Lazy<Regex> = Lazy::new(|| Regex::new(r"^https?://pobb\.in/([A-Za-z0-9_-]+)/?$").unwrap());
static NINJA: Lazy<Regex> = Lazy::new(|| Regex::new(r"^https?://poe\.ninja/poe2/pob/(?:raw/)?([A-Za-z0-9_-]+)/?$").unwrap());

/// From the clipboard text: a PoB code or a pobb.in link.
pub fn import(text: &str) -> Result<Build, String> {
    let t = text.trim();
    let link = POBBIN.captures(t).map(|c| format!("https://pobb.in/{}/raw", &c[1])).or_else(|| NINJA.captures(t).map(|c| format!("https://poe.ninja/poe2/pob/raw/{}", &c[1])));
    let code = if let Some(url) = link {
        ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(15))
            .user_agent(crate::trade::USER_AGENT)
            .build()
            .get(&url)
            .call()
            .map_err(|_| "The build site could not be reached".to_string())?
            .into_string()
            .map_err(|_| "The build site sent something unexpected".to_string())?
    } else if t.starts_with("http") {
        return Err("Copy the Path of Building code itself (most build sites have a \"Copy PoB\" button), or a pobb.in link".into());
    } else {
        t.to_string()
    };
    let b = parse_xml(&decode_code(&code)?)?;
    let mut s = store();
    s.build = Some(b.clone());
    save(&s);
    Ok(b)
}

pub fn clear() {
    let mut s = store();
    s.build = None;
    save(&s);
}

pub fn wear(slot: &str, item: Item) {
    let mut s = store();
    s.worn.insert(slot.to_string(), item);
    save(&s);
}

pub fn unwear(slot: &str) {
    let mut s = store();
    s.worn.remove(slot);
    save(&s);
}

/// Everything the Build tab shows.
pub fn overview() -> serde_json::Value {
    let s = store();
    let worn: HashMap<&String, String> = s.worn.iter().map(|(k, v)| (k, if v.name.is_empty() { v.base_type.clone() } else { v.name.clone() })).collect();
    serde_json::json!({ "build": s.build, "worn": worn })
}

// ---------------------------------------------------------------- matching

/// Which build slots an item class goes into.
pub fn slots_for(item_class: &str) -> Vec<&'static str> {
    let c = item_class.to_lowercase();
    match c.as_str() {
        "rings" => vec!["Ring 1", "Ring 2"],
        "amulets" => vec!["Amulet"],
        "belts" => vec!["Belt"],
        "body armours" => vec!["Body Armour"],
        "helmets" => vec!["Helmet"],
        "gloves" => vec!["Gloves"],
        "boots" => vec!["Boots"],
        "shields" | "bucklers" | "foci" | "quivers" => vec!["Weapon 2"],
        "life flasks" => vec!["Flask 1"],
        "mana flasks" => vec!["Flask 2"],
        "charms" => vec!["Charm 1", "Charm 2", "Charm 3"],
        _ if c.contains("bow") || c.contains("mace") || c.contains("sword") || c.contains("axe") || c.contains("staff") || c.contains("staves")
            || c.contains("wand") || c.contains("sceptre") || c.contains("spear") || c.contains("claw") || c.contains("dagger") || c.contains("flail")
            || c.contains("talisman") || c.contains("quarterstaff") => vec!["Weapon 1"],
        _ => vec![],
    }
}

fn key(text: &str) -> Option<(String, f64)> {
    // resistances and attributes count as totals, the way they matter for a build
    if let Some(v) = crate::pricing::ele_res(text) {
        return Some(("+#% total elemental resistance".into(), v));
    }
    if let Some(v) = crate::pricing::attributes(text) {
        return Some(("+# total to attributes".into(), v));
    }
    let m = parser::parse_mod_line(text, parser::ModKind::Explicit, "", "", None, &[])?;
    // "Adds 10 to 20 ..." counts as its average
    let v = if m.values.len() == 2 && m.template.to_lowercase().starts_with("adds") { (m.values[0] + m.values[1]) / 2.0 } else { m.values.first().copied().unwrap_or(0.0) };
    Some((normalize(&m.template), v))
}

fn keys_of(lines: &[String]) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    for l in lines {
        if let Some((k, v)) = key(l) {
            *out.entry(k).or_insert(0.0) += v;
        }
    }
    out
}

fn item_lines(it: &Item) -> Vec<String> {
    it.mods.iter().map(|m| m.text.clone()).collect()
}

/// How the checked item fits the build: wanted stats it has, and the difference to what the
/// player wears in that slot (or, if nothing is marked as worn, to the build's own item).
pub fn fit(item: &Item) -> Option<serde_json::Value> {
    let s = store();
    let build = s.build.as_ref()?;
    let slots = slots_for(&item.item_class);
    if slots.is_empty() {
        return None;
    }
    let target: Vec<&BuildItem> = build.items.iter().filter(|b| slots.contains(&b.slot.as_str())).collect();
    // a unique the build uses
    if item.rarity == "Unique" {
        let used = build.items.iter().find(|b| b.rarity == "Unique" && b.name.eq_ignore_ascii_case(&item.name));
        return Some(serde_json::json!({
            "uses_unique": used.is_some(),
            "slot": used.map(|b| b.slot.clone()).or_else(|| slots.first().map(|s| s.to_string())),
            "slots": slots,
            "wanted": [], "matched": [], "score": if used.is_some() { 1.0 } else { 0.0 },
            "deltas": [], "against": "", "against_name": "",
            "class": format!("{} {}", build.class, build.ascendancy).trim().to_string(),
        }));
    }
    // stats the build wants: from the build's item of this kind that is closest to the checked
    // one (for rings: the ring it shares the most stats with)
    let mine_keys = keys_of(&item_lines(item));
    let mut best: Option<(&BuildItem, usize)> = None;
    for t in target.iter().filter(|b| b.rarity != "Unique") {
        let ks = keys_of(&t.mods);
        let h = ks.keys().filter(|k| mine_keys.contains_key(*k)).count();
        if best.map_or(true, |(_, bh)| h > bh) {
            best = Some((t, h));
        }
    }
    let mut wanted: HashMap<String, (f64, String)> = HashMap::new();
    if let Some((t, _)) = best {
        for l in &t.mods {
            if let Some((k, v)) = key(l) {
                let e = wanted.entry(k).or_insert((0.0, l.clone()));
                e.0 = e.0.max(v);
            }
        }
    }
    let mine = keys_of(&item_lines(item));
    let matched: Vec<String> = item.mods.iter().filter(|m| key(&m.text).map_or(false, |(k, _)| wanted.contains_key(&k))).map(|m| m.text.clone()).collect();
    let hit = wanted.keys().filter(|k| mine.contains_key(*k)).count();
    let score = if wanted.is_empty() { 0.0 } else { hit as f64 / wanted.len() as f64 };
    // compare with what is worn in the slot (the weaker one for rings), else with the build item
    let (against, against_name, theirs) = {
        let worn: Vec<(&str, &Item)> = slots.iter().filter_map(|sl| s.worn.get(*sl).map(|w| (*sl, w))).collect();
        if !worn.is_empty() {
            let pick = worn
                .iter()
                .min_by(|a, b| {
                    let sa: f64 = keys_of(&item_lines(a.1)).iter().filter(|(k, _)| wanted.contains_key(*k)).map(|(_, v)| *v).sum();
                    let sb: f64 = keys_of(&item_lines(b.1)).iter().filter(|(k, _)| wanted.contains_key(*k)).map(|(_, v)| *v).sum();
                    sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
                })
                .copied()
                .unwrap();
            ("worn", if pick.1.name.is_empty() { pick.1.base_type.clone() } else { pick.1.name.clone() }, keys_of(&item_lines(pick.1)))
        } else if let Some((b, _)) = best {
            ("build", b.name.clone(), keys_of(&b.mods))
        } else {
            ("", String::new(), HashMap::new())
        }
    };
    // differences on the stats that matter for this build, biggest first
    let mut deltas: Vec<serde_json::Value> = Vec::new();
    if !against.is_empty() {
        let mut all: Vec<&String> = wanted.keys().collect();
        all.sort();
        for k in all {
            let (a, b) = (mine.get(k).copied().unwrap_or(0.0), theirs.get(k).copied().unwrap_or(0.0));
            let d = a - b;
            if d.abs() < 1e-9 {
                continue;
            }
            let sign = if d > 0.0 { "+" } else { "-" };
            let shown = if let Some(rest) = k.strip_prefix("adds # to # ") {
                format!("{sign}{} average {rest}", fmt(d.abs()))
            } else {
                k.trim_start_matches('+').replacen('#', &format!("{sign}{}", fmt(d.abs())), 1).replace('#', "")
            };
            deltas.push(serde_json::json!({ "text": tidy(&shown), "up": d > 0.0, "size": d.abs() / wanted.get(k).map_or(1.0, |w| w.0.max(1.0)) }));
        }
        deltas.sort_by(|a, b| b["size"].as_f64().partial_cmp(&a["size"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
        deltas.truncate(6);
    }
    let ups = deltas.iter().filter(|d| d["up"].as_bool() == Some(true)).count();
    let downs = deltas.len() - ups;
    Some(serde_json::json!({
        "uses_unique": false,
        "slot": slots.first(), "slots": slots,
        "wanted": wanted.values().map(|w| w.1.clone()).collect::<Vec<_>>(),
        "matched": matched, "hit": hit, "of": wanted.len(), "score": score,
        "deltas": deltas, "better": !deltas.is_empty() && ups > downs,
        "against": against, "against_name": against_name,
        "class": format!("{} {}", build.class, build.ascendancy).trim().to_string(),
    }))
}

fn fmt(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{}", v.round() as i64) } else { format!("{:.1}", v) }
}

/// Normalized templates are lower case; give the first letter back its capital.
fn tidy(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) if f.is_alphabetic() => f.to_uppercase().collect::<String>() + c.as_str(),
        Some(f) => f.to_string() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn code_of(xml: &str) -> String {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(xml.as_bytes()).unwrap();
        base64::engine::general_purpose::URL_SAFE.encode(e.finish().unwrap())
    }

    const XML: &str = r#"<?xml version="1.0"?><PathOfBuilding2><Build level="90" className="Ranger" ascendClassName="Deadeye" mainSocketGroup="1"/>
<Skills><SkillSet id="1"><Skill><Gem nameSpec="Lightning Arrow"/></Skill></SkillSet></Skills>
<Items activeItemSet="1">
<Item id="1">
Rarity: RARE
Doom Loop
Sapphire Ring
Unique ID: abc
Item Level: 82
LevelReq: 60
Implicits: 1
{tags:resistance}+(20-30)% to Cold Resistance
{range:1}+(120-139) to maximum Life
+(36-40)% to Lightning Resistance
</Item>
<Item id="2">
Rarity: UNIQUE
Splinterheart
Recurve Bow
Implicits: 0
(140-170)% increased Physical Damage
</Item>
<ItemSet id="1"><Slot name="Ring 1" itemId="1"/><Slot name="Weapon 1" itemId="2"/><Slot name="Ring 2" itemId="0"/></ItemSet>
</Items></PathOfBuilding2>"#;

    #[test]
    fn reads_a_pob_code() {
        let b = parse_xml(&decode_code(&code_of(XML)).unwrap()).unwrap();
        assert_eq!((b.class.as_str(), b.ascendancy.as_str(), b.level), ("Ranger", "Deadeye", 90));
        assert_eq!(b.main_skill, "Lightning Arrow");
        assert_eq!(b.items.len(), 2);
        let r = &b.items[0];
        assert_eq!((r.slot.as_str(), r.name.as_str(), r.base.as_str()), ("Ring 1", "Doom Loop", "Sapphire Ring"));
        assert!(r.mods.contains(&"+139 to maximum Life".to_string()), "{:?}", r.mods);
        assert!(r.mods.contains(&"+25% to Cold Resistance".to_string()), "{:?}", r.mods);
        assert_eq!(b.items[1].rarity, "Unique");
    }

    #[test]
    fn code_inside_other_text() {
        let code = std::fs::read_to_string(format!("{}/tests/pob/moba.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
        for wrapped in [format!("PoB code: \"{code}\""), format!("{}\r\n{}\u{200b}", &code[..5000], &code[5000..]), format!("{code}==")] {
            assert!(decode_code(&wrapped).is_ok());
        }
    }

    #[test]
    fn garbage_is_refused() {
        assert!(decode_code("hello world").is_err());
        assert!(decode_code("").is_err());
        assert!(parse_xml("<x/>").is_err());
        assert!(import("https://example.com/build").is_err());
    }

    #[test]
    fn real_codes() {
        for f in ["a", "b", "c", "d", "moba"] {
            let code = std::fs::read_to_string(format!("{}/tests/pob/{f}.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let b = parse_xml(&decode_code(&code).unwrap()).unwrap();
            eprintln!("{f}: {} {} lvl {} skill {:?}, {} items", b.class, b.ascendancy, b.level, b.main_skill, b.items.len());
            for it in &b.items {
                eprintln!("   {:<12} {:<8} {} / {}  {:?}", it.slot, it.rarity, it.name, it.base, it.mods.iter().take(3).collect::<Vec<_>>());
            }
            assert!(b.items.len() >= 5);
            assert!(b.items.iter().all(|i| i.mods.iter().all(|m| !m.starts_with("Bonded"))));
        }
    }

    #[test]
    fn slots() {
        assert_eq!(slots_for("Rings"), vec!["Ring 1", "Ring 2"]);
        assert_eq!(slots_for("Bows"), vec!["Weapon 1"]);
        assert_eq!(slots_for("Quarterstaves"), vec!["Weapon 1"]);
        assert!(slots_for("Stackable Currency").is_empty());
    }
}
