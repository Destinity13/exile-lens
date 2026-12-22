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
    /// instant buyout offer (can be bought at once, without the seller)
    pub instant: bool,
    /// how close this offer is to the checked item, 0..1
    pub sim: f64,
    /// "4 of 4" modifiers in range
    pub fit: String,
    #[serde(skip)]
    pub mods: std::collections::HashMap<String, f64>,
    #[serde(skip)]
    pub texts: std::collections::HashMap<String, String>,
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
    /// what the comparable offers say about this modifier (filled by the live search)
    pub insight: Option<String>,
    /// effect on the price: "up" (worth more), "flat" (hardly matters), "" unknown
    pub effect: String,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Summary {
    pub open_prefix: i32,
    pub open_suffix: i32,
    pub possible: Vec<crate::tiers::Possible>,
}

/// A modifier that most pricier comparable offers have and the checked item lacks
#[derive(Debug, Clone, Serialize, Default)]
pub struct Missing {
    pub text: String,
    pub count: usize,
    pub of: usize,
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
    /// common on pricier comparable offers, missing on this item
    pub missing: Vec<Missing>,
    /// how the comparable offers were searched, in words
    pub basis: String,
    /// totals compared as one stat (all elemental resistances, all attributes)
    pub totals: Vec<Total>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Total {
    pub text: String,
    pub insight: String,
    pub effect: String,
}

/// Trade site category of an item class. `true`: buyers of rare items of this class search by
/// the class and its damage or defences, not by one base type (martial weapons, armour pieces),
/// so comparable offers come from every base. `false`: the base itself matters (the skill a
/// wand, staff or sceptre grants, the implicit of a ring, amulet, belt or quiver), and the
/// category is only used when the base is not in the trade list.
fn category(item_class: &str) -> Option<(&'static str, bool)> {
    Some(match item_class {
        "Bows" => ("weapon.bow", true),
        "Crossbows" => ("weapon.crossbow", true),
        "Quarterstaves" => ("weapon.warstaff", true),
        "One Hand Maces" => ("weapon.onemace", true),
        "Two Hand Maces" => ("weapon.twomace", true),
        "One Hand Swords" => ("weapon.onesword", true),
        "Two Hand Swords" => ("weapon.twosword", true),
        "One Hand Axes" => ("weapon.oneaxe", true),
        "Two Hand Axes" => ("weapon.twoaxe", true),
        "Spears" => ("weapon.spear", true),
        "Flails" => ("weapon.flail", true),
        "Daggers" => ("weapon.dagger", true),
        "Claws" => ("weapon.claw", true),
        "Body Armours" => ("armour.chest", true),
        "Helmets" => ("armour.helmet", true),
        "Gloves" => ("armour.gloves", true),
        "Boots" => ("armour.boots", true),
        "Shields" => ("armour.shield", true),
        "Bucklers" => ("armour.buckler", true),
        "Foci" => ("armour.focus", true),
        "Staves" => ("weapon.staff", false),
        "Wands" => ("weapon.wand", false),
        "Sceptres" => ("weapon.sceptre", false),
        "Quivers" => ("armour.quiver", false),
        "Amulets" => ("accessory.amulet", false),
        "Rings" => ("accessory.ring", false),
        "Belts" => ("accessory.belt", false),
        "Jewels" => ("jewel", false),
        _ => return None,
    })
}

/// The category to search by instead of the base type, when that is the better comparison.
fn search_category(item: &Item) -> Option<&'static str> {
    if item.rarity == "Unique" {
        return None;
    }
    let (id, by_class) = category(&item.item_class)?;
    let known = trade::KNOWN.0.contains(&base_type(item));
    // an unidentified item is bought for its base and item level, so that one keeps its base
    let rare = (item.rarity == "Rare" || item.rarity == "Magic") && !item.unidentified && !item.mods.is_empty();
    (!known || (by_class && rare)).then_some(id)
}

pub fn base_type(item: &Item) -> String {
    // The name line of magic and normal items carries affixes or "Superior". Whenever the base
    // line is not a type the trade site knows as it stands, the longest known type inside the
    // item's lines is the base.
    if !trade::KNOWN.0.contains(&item.base_type) {
        let lines = [&item.base_type, &item.name];
        let best = trade::KNOWN.0.iter().filter(|t| t.len() >= 4 && lines.iter().any(|l| l.contains(t.as_str()))).max_by_key(|t| t.len());
        if let Some(b) = best {
            return b.clone();
        }
    }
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

/// What a kind of modifier usually means for the price (the stats buyers search for most).
fn demand(text: &str) -> f64 {
    let t = text.to_lowercase();
    if t.contains("to level of all") { 4.0 }
    else if t.contains("movement speed") { 3.0 }
    else if t.contains("to spirit") || t.contains("maximum spirit") { 2.5 }
    else if t.contains("increased physical damage") || (t.starts_with("adds") && t.contains("physical")) { 2.2 }
    else if t.contains("more spell damage") || t.contains("increased spell damage") { 2.0 }
    else if t.starts_with("adds") { 1.6 }
    else if t.contains("attack speed") || t.contains("cast speed") { 1.6 }
    else if t.contains("critical") { 1.3 }
    else if t.contains("maximum life") || t.contains("maximum energy shield") || t.contains("increased energy shield") { 1.5 }
    else if t.contains("all elemental resistances") { 1.2 }
    else if t.contains("resistance") { 0.8 }
    else if t.contains("maximum mana") { 0.6 }
    else { 0.3 }
}

/// Importance of a modifier for the price: tier quality on its own base, roll, and demand.
fn importance(m: &MatchedMod, item: &Item) -> f64 {
    let base = base_type(item);
    let count = if m.line.mod_name.is_empty() { None } else { crate::tiers::tier_info(&base, &m.line.mod_name, &m.line.affix, item.item_level).map(|t| t.tier_count) };
    let tq = match (m.line.tier, count) {
        (Some(t), Some(c)) if c > 1 => 1.0 - (t as f64 - 1.0) / (c as f64 - 1.0),
        (Some(t), _) => (1.0 - (t as f64 - 1.0) / 7.0).max(0.0),
        _ => 0.5,
    };
    let kind_bonus = match m.line.kind {
        ModKind::Fractured | ModKind::Desecrated => 1.0,
        _ => 0.0,
    };
    tq * 2.0 + m.line.roll_pct.unwrap_or(50.0) / 100.0 + demand(&m.line.text) + kind_bonus
}

/// The values that count as "the same" as ours on another item: small numbers (skill levels,
/// charm slots) exactly, larger ones from 10 % below to 25 % above.
fn window(v: f64) -> (f64, f64) {
    let a = v.abs();
    let (lo, hi) = if a <= 5.0 { (a, a) } else { ((a * 0.85).floor(), (a * 1.25).ceil()) };
    if v < 0.0 { (-hi, -lo) } else { (lo, hi) }
}

/// Comparison key of a modifier line: its template in lower case, and its value ("Adds 10 to 20"
/// counts as 15).
fn mod_key(text: &str) -> Option<(String, f64)> {
    let t = crate::tiers::clean(text);
    let m = crate::parser::parse_mod_line(&t, ModKind::Explicit, "", "", None, &[])?;
    let v = if m.values.len() == 2 && m.template.to_lowercase().starts_with("adds") { (m.values[0] + m.values[1]) / 2.0 } else { m.values.first().copied().unwrap_or(0.0) };
    Some((stats::normalize(&m.template), v))
}

/// "explicit.stat_123" / "stat.fractured.stat_123" -> "stat_123" (same stat whatever its kind)
fn stat_key(id: &str) -> String {
    id.rsplit('.').next().unwrap_or(id).to_string()
}

/// Modifiers of a fetched offer by stat (value parsed from the text), and their text.
fn offer_mods(v: &Value) -> (std::collections::HashMap<String, f64>, std::collections::HashMap<String, String>) {
    let mut vals = std::collections::HashMap::new();
    let mut texts = std::collections::HashMap::new();
    let (mut res, mut attr) = (0.0, 0.0);
    for f in ["explicitMods", "fracturedMods", "desecratedMods", "craftedMods", "implicitMods", "runeMods", "enchantMods"] {
        for e in v["item"][f].as_array().into_iter().flatten() {
            // the trade site sends either plain lines or objects with "description" and "hash"
            let (text, hash) = match e {
                Value::String(s) => (s.clone(), None),
                _ => (e["description"].as_str().unwrap_or("").to_string(), e["hash"].as_str().map(String::from)),
            };
            res += ele_res(&text).unwrap_or(0.0);
            attr += attributes(&text).unwrap_or(0.0);
            if matches!(f, "implicitMods" | "runeMods" | "enchantMods") {
                continue;
            }
            let Some((tk, val)) = mod_key(&text) else { continue };
            let k = hash.map(|h| stat_key(&h)).unwrap_or(tk);
            *vals.entry(k.clone()).or_insert(0.0) += val;
            texts.entry(k).or_insert_with(|| crate::tiers::clean(&text));
        }
    }
    for (k, key) in [("dps", "item_dps"), ("pdps", "item_pdps"), ("edps", "item_edps"), ("ar", "item_ar"), ("ev", "item_ev"), ("es", "item_es")] {
        if let Some(x) = v["item"]["extended"][k].as_f64() {
            vals.insert(key.into(), x);
        }
    }
    if res > 0.0 {
        vals.insert("pseudo_total_elemental_resistance".into(), res);
    }
    if attr > 0.0 {
        vals.insert("pseudo_total_attributes".into(), attr);
    }
    (vals, texts)
}

/// A stat of the checked item that the comparison looks at: one modifier, or a total such as
/// all elemental resistances together (the way buyers search for them).
struct Want {
    /// trade stat id
    id: String,
    key: String,
    /// value as the trade site counts it
    sv: f64,
    /// value as written on the item (for comparing with offers)
    v: f64,
    imp: f64,
    text: String,
    pseudo: bool,
}

/// Elemental resistance a line adds in total ("to all Elemental Resistances" counts three times).
pub fn ele_res(text: &str) -> Option<f64> {
    let text = &crate::tiers::clean(text);
    let t = text.to_lowercase();
    if !t.contains("resistance") || t.contains("chaos") || t.contains("maximum") || t.contains("penetrat") || t.contains("reduced") || t.contains("enemies") {
        return None;
    }
    let (_, v) = mod_key(text)?;
    let n = if t.contains("all elemental") { 3.0 } else { ["fire", "cold", "lightning"].iter().filter(|e| t.contains(*e)).count() as f64 };
    if n == 0.0 { None } else { Some(v * n) }
}

/// Attributes a line adds in total ("to all Attributes" counts three times).
pub fn attributes(text: &str) -> Option<f64> {
    let text = &crate::tiers::clean(text);
    let t = text.to_lowercase();
    if t.contains("requirement") || t.contains("per ") || t.contains("%") {
        return None;
    }
    let (_, v) = mod_key(text)?;
    let n = if t.contains("all attributes") { 3.0 } else { ["strength", "dexterity", "intelligence"].iter().filter(|e| t.contains(*e)).count() as f64 };
    if n == 0.0 || !t.trim_start().starts_with('+') { None } else { Some(v * n) }
}

/// Weapons are searched by their damage per second and armour by its defences, the way buyers
/// do. The modifiers that only feed those numbers are then not compared one by one.
fn local_to_props(item: &Item, text: &str) -> bool {
    let t = text.to_lowercase();
    let p = &item.props;
    if p.aps > 0.0 && p.dps() > 0.0 {
        if (t.starts_with("adds") && t.contains("damage")) || t.contains("increased physical damage") || t.contains("increased attack speed") {
            return true;
        }
    }
    let defence = |name: &str, value: f64| value > 0.0 && (t.contains(&format!("increased {name}")) || t.contains(&format!("to {name}")) || t.contains(&format!("to maximum {name}")));
    if defence("armour", p.armour) || defence("evasion", p.evasion) || defence("energy shield", p.es) {
        return !t.contains("recharge") && !t.contains("applies to");
    }
    false
}

fn equip_want(name: &str, v: f64, label: &str) -> Want {
    Want { id: format!("equip:{name}"), key: format!("item_{name}"), sv: v, v, imp: 5.0, text: format!("{} {label}", fmt_num(v.round())), pseudo: true }
}

/// The damage or defence numbers a buyer would search this item by.
fn equip_wants(item: &Item) -> Vec<Want> {
    let p = &item.props;
    let mut out = Vec::new();
    // The trade site compares physical damage and defences at 20 % quality. Quality is a
    // multiplier of its own, so an item below 20 % is counted as what it will be at 20 %
    // (corrupted items cannot gain quality and count as they are).
    let q = item.quality.unwrap_or(0) as f64;
    let qf = if !item.corrupted && q < 20.0 { 1.2 / (1.0 + q / 100.0) } else { 1.0 };
    let at = if qf > 1.0 { " at 20 % quality" } else { "" };
    if p.aps > 0.0 && p.dps() >= 10.0 {
        let (pd, ed) = (p.pdps() * qf, p.edps());
        let d = pd + ed + p.chaos * p.aps;
        if pd >= d * 0.6 {
            out.push(equip_want("pdps", pd, &format!("physical DPS{at}")));
        } else if ed >= d * 0.6 {
            out.push(equip_want("edps", ed, "elemental DPS"));
        } else {
            out.push(equip_want("dps", d, &format!("total DPS{at}")));
        }
        return out;
    }
    let top = p.armour.max(p.evasion).max(p.es);
    if top >= 20.0 {
        for (name, v, label) in [("ar", p.armour, "Armour"), ("ev", p.evasion, "Evasion"), ("es", p.es, "Energy Shield")] {
            if v >= top * 0.3 {
                out.push(equip_want(name, (v * qf).round(), &format!("{label}{at}")));
            }
        }
    }
    out
}

/// The stats to compare: resistances and attributes as totals over all lines (implicits too),
/// every other modifier on its own.
fn make_wants(item: &Item, cands: &[&MatchedMod]) -> Vec<Want> {
    let mut out = equip_wants(item);
    let res: f64 = item.mods.iter().filter_map(|m| ele_res(&m.text)).sum();
    let attr: f64 = item.mods.iter().filter_map(|m| attributes(&m.text)).sum();
    for m in cands.iter().take(8) {
        if ele_res(&m.line.text).is_some() || attributes(&m.line.text).is_some() || local_to_props(item, &m.line.text) {
            continue;
        }
        let (Some(id), Some(sv), Some((_, v))) = (m.stat_id.clone(), m.value, mod_key(&m.line.text)) else { continue };
        out.push(Want { key: stat_key(&id), id, sv, v, imp: importance(m, item), text: m.line.text.clone(), pseudo: false });
    }
    if res >= 20.0 {
        out.push(Want { id: "pseudo.pseudo_total_elemental_resistance".into(), key: "pseudo_total_elemental_resistance".into(), sv: res, v: res, imp: 1.0 + (res / 40.0).min(2.5), text: format!("+{}% total Elemental Resistance", fmt_num(res)), pseudo: true });
    }
    if attr >= 15.0 {
        out.push(Want { id: "pseudo.pseudo_total_attributes".into(), key: "pseudo_total_attributes".into(), sv: attr, v: attr, imp: 0.6 + (attr / 60.0).min(1.0), text: format!("+{} total to Attributes", fmt_num(attr)), pseudo: true });
    }
    out.sort_by(|a, b| b.imp.partial_cmp(&a.imp).unwrap_or(std::cmp::Ordering::Equal));
    out.truncate(7);
    out
}

impl Want {
    fn equip(&self) -> bool {
        self.id.starts_with("equip:")
    }
    /// values that count as "the same" on another item
    fn range(&self) -> (f64, f64) {
        if self.equip() { ((self.v * 0.9).floor(), (self.v * 1.2).ceil()) } else { window(self.v) }
    }
}

fn want_filter(w: &Want, bounded: bool) -> Option<Value> {
    if w.equip() {
        return None;
    }
    let id = &w.id;
    let (lo, hi) = window(w.sv);
    Some(if bounded { json!({"id": id, "value": {"min": lo, "max": hi}}) } else { json!({"id": id, "value": {"min": lo}}) })
}

/// Search for comparable items: the key modifiers must be there, of the others all but one
/// (or two when relaxed). Values must sit in the window around ours.
fn compare_query(item: &Item, req: &[&Want], opt: &[&Want], opt_min: usize, bounded: bool) -> Value {
    let mut q = build_query(item, &[]);
    if let Some(tf) = q["query"]["filters"]["type_filters"]["filters"].as_object_mut() {
        tf.remove("ilvl");
    }
    // damage per second and defences are filters of their own on the trade site
    for w in req.iter().chain(opt.iter()).filter(|w| w.equip()) {
        let (lo, hi) = w.range();
        q["query"]["filters"]["equipment_filters"]["filters"][&w.id["equip:".len()..]] = if bounded { json!({"min": lo, "max": hi}) } else { json!({"min": lo}) };
    }
    let mut groups = Vec::new();
    let r: Vec<Value> = req.iter().filter_map(|w| want_filter(w, bounded)).collect();
    if !r.is_empty() {
        groups.push(json!({"type": "and", "filters": r}));
    }
    let o: Vec<Value> = opt.iter().filter_map(|w| want_filter(w, bounded)).collect();
    if !o.is_empty() && opt_min > 0 {
        groups.push(json!({"type": "count", "value": {"min": opt_min.min(o.len())}, "filters": o}));
    }
    if groups.is_empty() {
        groups.push(json!({"type": "and", "filters": []}));
    }
    q["query"]["stats"] = json!(groups);
    q
}

/// The comparable search without asking the trade site first (the trade site button).
fn offline_query(item: &Item, cands: &[&MatchedMod]) -> Value {
    let wants = make_wants(item, cands);
    let req: Vec<&Want> = wants.iter().enumerate().filter(|(i, w)| *i == 0 || w.equip() || demand(&w.text) >= 3.0).map(|(_, w)| w).collect();
    let opt: Vec<&Want> = wants.iter().filter(|w| !req.iter().any(|r| std::ptr::eq(*r, *w))).collect();
    let n = opt.len();
    compare_query(item, &req, &opt, n.saturating_sub(1).max(if n > 0 { 1 } else { 0 }), true)
}

/// How close an offer is to our item: each of our modifiers counts with its importance.
/// `open`: the search had no upper limits (nothing close exists), so better values are expected
/// and count nearly as much as values in range.
fn similarity(wants: &[Want], mods: &std::collections::HashMap<String, f64>, open: bool) -> (f64, usize) {
    if wants.is_empty() {
        return (1.0, 0);
    }
    let (mut got, mut total, mut in_range) = (0.0, 0.0, 0);
    for w in wants {
        total += w.imp;
        if let Some(lv) = mods.get(&w.key) {
            let (lo, hi) = w.range();
            let (lo, hi) = (lo.min(hi), lo.max(hi));
            let s = if *lv >= lo && *lv <= hi {
                in_range += 1;
                1.0
            } else if lv.abs() > hi.abs() {
                if open { 0.8 } else { 0.35 } // clearly better than ours: it costs more for a reason
            } else {
                0.7
            };
            got += w.imp * s;
        }
    }
    (if total > 0.0 { got / total } else { 0.0 }, in_range)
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
        match search_category(item) {
            Some(cat) => type_filters["category"] = json!({"option": cat}),
            None => {
                query.insert("type".into(), json!(base_type(item)));
            }
        }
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
    // only a clearly fake price counts as bait: far below the next offers, with enough offers to tell
    while idx.len() >= 8 && start + 2 < idx.len() && start < 3 {
        if listings[idx[start]].exalted < 0.25 * listings[idx[start + 2]].exalted {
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
    // offers far from our item do not count
    for l in listings.iter_mut().filter(|l| l.kept && l.sim < 0.6) {
        l.kept = false;
        l.reason = "not comparable".into();
    }
    let v: Vec<(f64, f64)> = listings.iter().filter(|l| l.kept).map(|l| (l.exalted, (-l.age_hours / 240.0).exp().max(0.15) * l.sim.powi(4) * if l.instant { 1.0 } else { 0.6 })).collect();
    if v.is_empty() {
        return None;
    }
    // asking prices: what sells is the cheap end of the comparable offers
    let (fast, fair, high) = (weighted_quantile(&v, 0.10), weighted_quantile(&v, 0.30), weighted_quantile(&v, 0.60));
    let spread = if fast > 0.0 { fair / fast } else { 99.0 };
    let n = v.len();
    let confidence = if n >= 10 && spread <= 2.0 { "high" } else if n >= 5 && spread <= 4.0 { "medium" } else { "low" };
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
        instant: !v["listing"]["fee"].is_null(),
        sim: 1.0,
        fit: String::new(),
        mods: offer_mods(v).0,
        texts: offer_mods(v).1,
    })
}

fn median(v: &mut Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if v.is_empty() { 0.0 } else if v.len() % 2 == 1 { v[v.len() / 2] } else { (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0 }
}

/// Live market search for comparable items (at most two searches), then an estimate from the
/// offers that are really close to ours, and per modifier what the offers say about it.
fn live_search(item: &Item, cands: &[&MatchedMod], trade: &trade::Trade, ninja: &Ninja, league: &str, res: &mut PriceResult) -> Vec<String> {
    let dropped = Vec::new();
    // never send a search the trade site would reject: the base type (and unique name) must be known
    let q0 = build_query(item, &[]);
    let by_category = !q0["query"]["filters"]["type_filters"]["filters"]["category"].is_null();
    let type_ok = by_category || q0["query"]["type"].as_str().map_or(false, |t| trade::KNOWN.0.contains(t));
    let name_ok = q0["query"]["name"].as_str().map_or(true, |n| trade::KNOWN.1.contains(n));
    if !type_ok || !name_ok {
        eprintln!("[check] not in the trade list: class {:?}, rarity {}, name {:?}, base {:?}", item.item_class, item.rarity, item.name, item.base_type);
        res.note = "This item type is not in the trade list of this version. Use the trade site button.".into();
        return dropped;
    }
    let wants = make_wants(item, cands);
    let req: Vec<&Want> = wants.iter().enumerate().filter(|(i, w)| *i == 0 || w.equip() || demand(&w.text) >= 3.0).map(|(_, w)| w).collect();
    let opt: Vec<&Want> = wants.iter().filter(|w| !req.iter().any(|r| std::ptr::eq(*r, *w))).collect();
    let n = opt.len();
    // Up to two searches, all with the value window around our numbers:
    //   1. the key stats plus all but one of the others
    //   2. many results -> ask for every stat (the cheapest of those is the real price)
    //      few results  -> ask for fewer of the side stats
    // Only when instant buyout has next to nothing, one more search adds in-person offers.
    //   3. still next to nothing -> anything at least as good (key stats only, no upper limits),
    //      in-person offers of online players included
    const EXACT: usize = usize::MAX;
    const WIDE: usize = usize::MAX - 1;
    let strict = if n >= 2 { n - 1 } else { n };
    let mut search: Option<(trade::SearchResult, Value, usize, bool)> = None;
    let run = |opt_min: usize, status: Option<&str>, search: &mut Option<(trade::SearchResult, Value, usize, bool)>, take: &dyn Fn(u64, Option<u64>) -> bool| -> Result<u64, String> {
        // usize::MAX = the exact search: every side stat that matters must be there as well
        let mut q = if opt_min == EXACT {
            let must: Vec<&Want> = req.iter().copied().chain(opt.iter().copied().filter(|w| w.imp >= 1.2)).collect();
            compare_query(item, &must, &[], 0, true)
        } else if opt_min == WIDE {
            compare_query(item, &req, &[], 0, false)
        } else {
            compare_query(item, &req, &opt, opt_min, true)
        };
        if let Some(s) = status {
            q["query"]["status"]["option"] = json!(s);
        }
        let s = trade.search(league, &q)?;
        let total = s.total;
        if take(total, search.as_ref().map(|o| o.0.total)) {
            *search = Some((s, q, opt_min, opt_min != WIDE));
        }
        Ok(total)
    };
    let first = match run(strict, None, &mut search, &|_, _| true) {
        Ok(t) => t,
        Err(e) => {
            res.note = e;
            return dropped;
        }
    };
    let with_in_person;
    if first > 60 && n >= 2 {
        // plenty of comparable offers: narrow down to the ones with everything we have
        let _ = run(EXACT, None, &mut search, &|new, _| new >= 10);
    } else if first < 8 && strict > 0 {
        let _ = run(strict.saturating_sub(if n >= 3 { 1 } else { strict }), None, &mut search, &|new, old| old.map_or(true, |o| new > o));
    }
    if search.as_ref().map_or(true, |s| s.0.total < 3) && !req.is_empty() {
        let _ = run(WIDE, Some("available"), &mut search, &|new, old| old.map_or(true, |o| new > o));
    }
    let wide = search.as_ref().map_or(false, |s| s.2 == WIDE);
    with_in_person = wide && trade::offers() == "securable";
    let Some((s, q, opt_min, bounded)) = search else { return dropped };
    res.total = s.total;
    res.url = Some(trade::site_link(league, &q));
    let key_names: Vec<String> = req.iter().map(|w| short(&w.text)).collect();
    let _ = bounded;
    res.basis = if key_names.is_empty() && n == 0 {
        "Same item on the trade site".to_string()
    } else if wide {
        format!("Nothing close to this item is on offer. Shown instead: offers with at least {}, so they are as good or better", key_names.join(", "))
    } else if opt_min == EXACT {
        let extra = opt.iter().filter(|w| w.imp >= 1.2).count();
        format!("Must have {}{}, values close to yours", key_names.join(", "), if extra > 0 { format!(" and your {extra} other stats that matter") } else { String::new() })
    } else if n == 0 || opt_min == 0 {
        format!("Must have {}, values close to yours", key_names.join(", "))
    } else {
        format!("Must have {}, plus {} of your {} other stats, values close to yours", key_names.join(", "), opt_min, n)
    };
    if by_category {
        res.basis = format!("Any base of this item class. {}", res.basis);
    }
    res.basis = format!("{}. {}", res.basis, if with_in_person { "Too few instant buyout offers, so in-person offers are included" } else if trade::offers() == "securable" { "Instant buyout offers only" } else { "In-person offers of online players" });
    let raw = match trade.fetch(&s, 40) {
        Ok(r) => r,
        Err(e) => {
            res.note = e;
            return dropped;
        }
    };
    if let Some(path) = std::env::var_os("EXILE_LENS_DUMP") {
        let _ = std::fs::write(path, serde_json::to_string_pretty(&raw.iter().take(3).collect::<Vec<_>>()).unwrap_or_default());
    }
    let mut l: Vec<Listing> = raw.iter().filter_map(|v| listing_from(v, ninja)).collect();
    for x in l.iter_mut() {
        let (sim, in_range) = similarity(&wants, &x.mods, wide);
        x.sim = sim;
        x.fit = if wants.is_empty() { String::new() } else { format!("{in_range} of {} in range", wants.len()) };
    }
    l.sort_by(|a, b| a.exalted.partial_cmp(&b.exalted).unwrap_or(std::cmp::Ordering::Equal));
    res.estimate = estimate(&mut l);
    if wide {
        // offers that are as good or better: a ceiling, not a precise price
        if let Some(e) = res.estimate.as_mut() {
            e.confidence = "low".into();
        }
    }
    if res.estimate.is_none() && res.note.is_empty() {
        res.note = if l.is_empty() {
            "Nothing with these stats is on offer right now, not even from players who are online, so there is no market price. That can also mean the item is rare: look at the trade site before you sell it cheap. The roll ratings below tell you how good it is.".into()
        } else {
            "The few offers found are too far from this item to name a price.".into()
        };
    }
    res.icons = crate::icons::for_ids(l.iter().map(|x| x.currency.as_str()));
    if res.item_icon.is_none() {
        res.item_icon = raw.iter().find_map(|v| v["item"]["icon"].as_str().map(String::from));
    }
    // what the comparable offers say about each modifier and about what is missing
    let kept: Vec<&Listing> = l.iter().filter(|x| x.kept).collect();
    let fair = res.estimate.as_ref().map(|e| e.fair).unwrap_or(0.0);
    let div = ninja.div_in_ex;
    let money = |ex: f64| if div > 0.0 && ex >= div { format!("{:.1} div", ex / div) } else { format!("{} ex", fmt_num((ex * 10.0).round() / 10.0)) };
    let mut insights: std::collections::HashMap<String, (String, String)> = Default::default();
    for w in &wants {
        let mut lines = Vec::new();
        let mut effect = String::new();
        let vals: Vec<f64> = kept.iter().filter_map(|x| x.mods.get(&w.key).copied()).collect();
        if vals.len() >= 3 {
            let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
            let not_more = vals.iter().filter(|v| v.abs() <= w.v.abs() + 1e-9).count();
            let share = (not_more as f64 / vals.len() as f64 * 100.0).round();
            if (hi - lo).abs() < 1e-9 {
                lines.push(format!("All {} comparable offers have {}", vals.len(), fmt_num(lo)));
            } else {
                let mut sorted = vals.clone();
                let typical = (median(&mut sorted) * 10.0).round() / 10.0;
                let verdict = if share >= 75.0 { "better than most" } else if share >= 40.0 { "about average" } else { "lower than most" };
                lines.push(format!("Comparable offers typically have {}, yours is {verdict} ({}% have the same or less)", fmt_num(typical), share));
            }
        } else if !kept.is_empty() {
            lines.push(format!("Only {} of {} comparable offers have it, too few to judge its price", vals.len(), kept.len()));
        }
        let mut with: Vec<f64> = kept.iter().filter(|x| x.mods.contains_key(&w.key)).map(|x| x.exalted).collect();
        let mut without: Vec<f64> = kept.iter().filter(|x| !x.mods.contains_key(&w.key)).map(|x| x.exalted).collect();
        if with.len() >= 3 && without.len() >= 3 {
            let d = median(&mut with) - median(&mut without);
            if d > (fair * 0.1).max(0.5) {
                lines.push(format!("Offers with it cost about {} more", money(d)));
                effect = "up".into();
            } else {
                lines.push("Hardly changes the price of comparable offers".into());
                effect = "flat".into();
            }
        } else if with.len() >= 3 && without.is_empty() && !kept.is_empty() && !req.iter().any(|r| r.key == w.key) {
            lines.push("Every comparable offer has it: buyers expect it on items like this".into());
            effect = "up".into();
        }
        if !lines.is_empty() {
            if w.pseudo {
                res.totals.push(Total { text: w.text.clone(), insight: lines.join(". "), effect: effect.clone() });
            } else {
                insights.insert(w.text.clone(), (lines.join(". "), effect));
            }
        }
    }
    INSIGHTS.with(|c| *c.borrow_mut() = insights);
    // common on the pricier half of the comparable offers, missing on ours
    let ours: std::collections::HashSet<String> = stats::match_item(item).iter().filter_map(|m| m.stat_id.as_ref().map(|s| stat_key(s))).collect();
    let pricier: Vec<&&Listing> = kept.iter().filter(|x| x.exalted >= fair).collect();
    if pricier.len() >= 3 {
        let mut count: std::collections::HashMap<&String, usize> = Default::default();
        for x in &pricier {
            for k in x.mods.keys() {
                if !ours.contains(k) {
                    *count.entry(k).or_insert(0) += 1;
                }
            }
        }
        let mut m: Vec<(&String, usize)> = count
            .into_iter()
            .filter(|(_, c)| *c * 100 >= pricier.len() * 40 && *c >= 2)
            .filter(|(k, _)| !k.starts_with("pseudo") && !k.starts_with("item_"))
            .filter(|(k, _)| pricier.iter().find_map(|x| x.texts.get(*k)).map_or(true, |t| !local_to_props(item, t)))
            // resistances and attributes are judged as totals, not line by line
            .filter(|(k, _)| pricier.iter().find_map(|x| x.texts.get(*k)).map_or(true, |t| ele_res(t).is_none() && attributes(t).is_none()))
            .collect();
        m.sort_by(|a, b| b.1.cmp(&a.1));
        let text_of = |k: &String| pricier.iter().find_map(|x| x.texts.get(k).cloned()).unwrap_or_else(|| tidy_key(k));
        res.missing = m.into_iter().take(3).map(|(k, c)| Missing { text: text_of(k), count: c, of: pricier.len() }).collect();
    }
    res.listings = l;
    dropped
}

thread_local! {
    static INSIGHTS: std::cell::RefCell<std::collections::HashMap<String, (String, String)>> = Default::default();
}

/// "+3 to level of all cold spell skills" -> "+3 Cold Spell Skills" style short name for the basis line
fn short(text: &str) -> String {
    let t = crate::tiers::clean(text);
    if t.len() > 34 { format!("{}…", &t[..t.char_indices().nth(32).map(|c| c.0).unwrap_or(t.len())]) } else { t }
}

/// A comparison key back to readable text: "# to maximum mana" -> "# to maximum Mana" (first letter up).
fn tidy_key(k: &str) -> String {
    let s = k.replace('#', "X");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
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
    cands.sort_by(|a, b| importance(b, item).partial_cmp(&importance(a, item)).unwrap_or(std::cmp::Ordering::Equal));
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
        missing: vec![],
        basis: String::new(),
        totals: vec![],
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
    candidates.sort_by(|a, b| importance(b, &item).partial_cmp(&importance(a, &item)).unwrap_or(std::cmp::Ordering::Equal));
    // link to the same search on the official trade site (opened in the browser by the user)
    res.url = Some(crate::trade::site_link(league, &offline_query(&item, &candidates)));
    let mut dropped: Vec<String> = Vec::new();
    INSIGHTS.with(|c| c.borrow_mut().clear());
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
                insight: INSIGHTS.with(|c| c.borrow().get(&m.line.text).map(|x| x.0.clone())),
                effect: INSIGHTS.with(|c| c.borrow().get(&m.line.text).map(|x| x.1.clone()).unwrap_or_default()),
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
        Listing { exalted: p, amount: p, currency: "exalted".into(), account: acc.into(), age_hours: age, kept: true, reason: String::new(), instant: true, sim: 1.0, fit: String::new(), mods: Default::default(), texts: Default::default() }
    }

    /// The Gale Goad case: the search must require the skill levels, allow a missing side
    /// modifier, and keep values in a window around ours.
    #[test]
    fn comparable_search_for_a_staff() {
        let t = include_str!("../tests/items/staff.txt");
        let it = crate::parser::parse(t).unwrap();
        let matched = stats::match_item(&it);
        let c: Vec<&MatchedMod> = matched.iter().filter(|m| m.stat_id.is_some() && m.value.is_some() && m.line.kind != ModKind::Implicit).collect();
        let q = offline_query(&it, &c);
        let s = q["query"]["stats"].to_string();
        eprintln!("{}", serde_json::to_string_pretty(&q["query"]["stats"]).unwrap());
        let and = &q["query"]["stats"][0];
        assert_eq!(and["type"], "and");
        assert_eq!(and["filters"].as_array().unwrap().len(), 1, "only the skill levels are required: {s}");
        assert_eq!(and["filters"][0]["value"]["min"], 3.0);
        assert_eq!(and["filters"][0]["value"]["max"], 3.0);
        let cnt = &q["query"]["stats"][1];
        assert_eq!(cnt["type"], "count");
        assert_eq!(cnt["value"]["min"], 2);
        // +176 mana: offers from 149 to 220 count as the same
        assert!(s.contains("149") && s.contains("220"), "{s}");
        // similarity: a staff with +154 mana, +3 cold, 67% crit and no curse mod is close
        let wants = make_wants(&it, &c);
        let fetched = json!({"item": {"explicitMods": [
            {"description": "+154 to maximum [Mana|Mana]", "hash": "stat.explicit.stat_1050105434"},
            {"description": "+3 to Level of all [Cold|Cold] [Spell|Spell] Skills", "hash": "stat.explicit.stat_2254480358"},
            {"description": "67% increased [Critical|Critical Hit Chance] for [Spell|Spells]", "hash": "stat.explicit.stat_737908626"},
            {"description": "Gain 20 Mana per enemy killed", "hash": "stat.explicit.stat_1368271171"}]}});
        let (offer, texts) = offer_mods(&fetched);
        assert_eq!(texts.get("stat_1368271171").map(|s| s.as_str()), Some("Gain 20 Mana per enemy killed"));
        let (sim, in_range) = similarity(&wants, &offer, false);
        eprintln!("sim {sim:.2}, {in_range} in range");
        assert!(sim > 0.75 && in_range == 3, "{sim} {in_range}");
    }

    fn offline(file: &str) -> (Item, Value) {
        let it = crate::parser::parse(file).unwrap();
        let matched = stats::match_item(&it);
        let c: Vec<&MatchedMod> = matched.iter().filter(|m| m.stat_id.is_some() && m.value.is_some() && m.line.kind != ModKind::Implicit).collect();
        let q = offline_query(&it, &c);
        (it, q)
    }

    /// A bow is searched by its physical DPS; damage and attack speed modifiers are not
    /// compared one by one, the skill levels stay required.
    #[test]
    fn weapons_by_dps() {
        let (it, q) = offline(include_str!("../tests/items/bow.txt"));
        assert!((it.props.pdps() - 259.38).abs() < 0.1, "{}", it.props.pdps());
        let eq = &q["query"]["filters"]["equipment_filters"]["filters"];
        assert_eq!(eq["pdps"]["min"], 233.0, "{q}");
        assert_eq!(eq["pdps"]["max"], 312.0);
        let s = q["query"]["stats"].to_string();
        eprintln!("{s}");
        assert_eq!(q["query"]["status"]["option"], "securable");
        // no filter for local damage or attack speed
        let ids: Vec<String> = stats::match_item(&it).iter().filter(|m| local_to_props(&it, &m.line.text)).filter_map(|m| m.stat_id.clone()).collect();
        assert_eq!(ids.len(), 4);
        assert!(ids.iter().all(|id| !s.contains(id.as_str())), "{s}");
        assert_eq!(q["query"]["stats"][0]["type"], "and");
        // an offer with fitting DPS and the skill levels is close, whatever its damage rolls are
        let matched = stats::match_item(&it);
        let c: Vec<&MatchedMod> = matched.iter().filter(|m| m.stat_id.is_some() && m.value.is_some()).collect();
        let wants = make_wants(&it, &c);
        let levels = wants.iter().find(|w| w.text.contains("Projectile")).expect("levels").key.clone();
        let offer = json!({"item": {"extended": {"pdps": 270.5, "dps": 330.0}, "explicitMods": [{"description": "+3 to Level of all [Projectile] Skills", "hash": format!("stat.explicit.{levels}")}]}});
        let (sim, _) = similarity(&wants, &offer_mods(&offer).0, false);
        assert!(sim > 0.7, "{sim}");
    }

    #[test]
    fn armour_by_defences() {
        let (it, q) = offline(include_str!("../tests/items/robe.txt"));
        let eq = &q["query"]["filters"]["equipment_filters"]["filters"];
        assert_eq!(eq["es"]["min"], 370.0, "{q}");
        assert!(eq["ar"].is_null() && eq["ev"].is_null());
        let s = q["query"]["stats"].to_string();
        // local energy shield modifiers are not searched, life and total resistance are
        assert!(local_to_props(&it, "88% increased Energy Shield") && local_to_props(&it, "+62 to maximum Energy Shield"));
        assert!(!local_to_props(&it, "+112 to maximum Life"));
        assert!(s.contains("pseudo.pseudo_total_elemental_resistance"), "{s}");
        // on a ring the same words are a global modifier and stay
        let ring = crate::parser::parse(include_str!("../tests/items/rare.txt")).unwrap();
        assert!(!local_to_props(&ring, "+62 to maximum Energy Shield"));
    }

    #[test]
    fn resistances_as_one_total() {
        let it = crate::parser::parse(include_str!("../tests/items/rare.txt")).unwrap();
        let matched = stats::match_item(&it);
        let c: Vec<&MatchedMod> = matched.iter().filter(|m| m.stat_id.is_some() && m.value.is_some() && m.line.kind != ModKind::Implicit).collect();
        let w = make_wants(&it, &c);
        let res = w.iter().find(|w| w.pseudo && w.key == "pseudo_total_elemental_resistance").expect("total res");
        // 24 cold (implicit) + 11 x 3 all elemental + 38 lightning
        assert_eq!(res.sv, 95.0);
        assert!(!w.iter().any(|w| !w.pseudo && w.text.contains("Resistance")));
        let offer = json!({"item": {"implicitMods": ["+20% to [Cold|Cold] Resistance"], "explicitMods": [
            {"description": "+40% to [Fire|Fire] Resistance", "hash": "stat.explicit.stat_3372524247"},
            {"description": "+12% to all [ElementalResistances|Elemental Resistances]", "hash": "stat.explicit.stat_2901986750"}]}});
        assert_eq!(offer_mods(&offer).0.get("pseudo_total_elemental_resistance"), Some(&96.0));
    }

    #[test]
    fn removes_bait_and_duplicates() {
        let mut v = vec![l(1.0, "bait", 1.0), l(20.0, "a", 2.0), l(21.0, "a", 2.0), l(22.0, "b", 5.0), l(25.0, "c", 1.0), l(26.0, "d", 1.0), l(30.0, "e", 3.0), l(31.0, "f", 3.0), l(32.0, "g", 3.0)];
        let e = estimate(&mut v).unwrap();
        assert!(!v[0].kept);
        assert!(!v[2].kept);
        assert!(e.fast >= 20.0 && e.fair <= 26.0, "{e:?}");
        // with few offers a cheap one is a real deal, not bait
        let mut few = vec![l(7.0, "a", 1.0), l(14.0, "b", 1.0), l(28.0, "c", 1.0), l(35.0, "d", 1.0), l(36.0, "e", 1.0)];
        estimate(&mut few).unwrap();
        assert!(few[0].kept && few[1].kept);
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
    #[test]
    fn base_of_items_with_affixes_in_the_name() {
        let magic = crate::parser::parse("Item Class: Life Flasks\nRarity: Magic\nSeething Ultimate Life Flask of the Abundant\n--------\nItem Level: 80\n").unwrap();
        assert_eq!(base_type(&magic), "Ultimate Life Flask");
        let normal = crate::parser::parse("Item Class: Body Armours\nRarity: Normal\nSuperior Vile Robe\n--------\nQuality: +12% (augmented)\nEnergy Shield: 201 (augmented)\n--------\nItem Level: 80\n").unwrap();
        assert_eq!(base_type(&normal), "Vile Robe");
        let rare = crate::parser::parse(include_str!("../tests/items/robe.txt")).unwrap();
        assert_eq!(base_type(&rare), "Vile Robe");
    }

    #[test]
    fn rare_weapons_and_armour_are_searched_by_class() {
        let cat = |q: &Value| q["query"]["filters"]["type_filters"]["filters"]["category"]["option"].as_str().map(String::from);
        let bow = crate::parser::parse(include_str!("../tests/items/bow.txt")).unwrap();
        let q = build_query(&bow, &[]);
        assert_eq!(cat(&q).as_deref(), Some("weapon.bow"));
        assert!(q["query"]["type"].is_null());
        let robe = crate::parser::parse(include_str!("../tests/items/robe.txt")).unwrap();
        assert_eq!(cat(&build_query(&robe, &[])).as_deref(), Some("armour.chest"));
        // the base matters for rings (implicit) and staves (granted skill): searched by base
        for (text, base) in [(include_str!("../tests/items/rare.txt"), "Sapphire Ring"), (include_str!("../tests/items/staff.txt"), "Chiming Staff")] {
            let item = crate::parser::parse(text).unwrap();
            let q = build_query(&item, &[]);
            assert_eq!(cat(&q), None, "{base}");
            assert_eq!(q["query"]["type"].as_str(), Some(base));
        }
        // uniques always by name and base
        let uniq = crate::parser::parse(include_str!("../tests/items/uniq.txt")).unwrap();
        assert_eq!(cat(&build_query(&uniq, &[])), None);
    }

    #[test]
    fn damage_and_defences_count_at_20_quality() {
        let mut bow = crate::parser::parse(include_str!("../tests/items/bow.txt")).unwrap();
        let at20 = equip_wants(&bow)[0].v;
        // the same bow without quality: its numbers are lower by the quality multiplier, the search value is the same
        bow.quality = Some(0);
        bow.props.phys /= 1.2;
        let at0 = equip_wants(&bow)[0].v;
        assert!((at20 - at0).abs() < 0.01, "{at20} vs {at0}");
        assert!(equip_wants(&bow)[0].text.contains("at 20 % quality"));
        // corrupted items stay as they are
        bow.corrupted = true;
        assert!(equip_wants(&bow)[0].v < at20 - 20.0);
    }

}
