//! Exile Lens: price-check overlay for Path of Exile 2 (Linux and Windows).
//!
//! What it does to the game: nothing but one copy shortcut per press of the user's hotkey. It
//! never reads or changes game files or memory. The only game file it looks at is the log file
//! Client.txt, read-only.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod build;
mod clientlog;
#[cfg(unix)]
mod clipboard;
mod config;
mod core;
mod history;
#[cfg(unix)]
mod hotkey;
mod icons;
#[cfg(unix)]
mod input;
mod keys;
#[cfg(unix)]
#[path = "linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
mod ninja;
mod parser;
mod pricing;
mod stats;
mod tiers;
mod trade;
mod updater;

use std::io::Read;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--parse-test") {
        // developer aid: parse clipboard-like text from stdin
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).ok();
        let it = parser::parse(&s);
        println!("{}", serde_json::to_string_pretty(&it).unwrap());
        if let Some(it) = it {
            println!("QUERY {}", pricing::query_json(&it));
            for m in stats::match_item(&it) {
                println!("{:<50} -> {:?} {:?}", m.line.template, m.stat_id, m.value);
            }
        }
        return;
    }
    // developer check: price one item text file with the live search (2 searches at most)
    // developer check: price item text files with the live search, all in this one process so the
    // rate limiter covers the whole run, with a pause between items
    if let Some(i) = args.iter().position(|a| a == "--price-file") {
        let league = std::env::var("EXILE_LENS_LEAGUE").unwrap_or_else(|_| "Conquerors of Wraeclast".into());
        let mut n = ninja::Ninja::new(&league);
        let _ = n.refresh();
        let t = trade::Trade::new();
        for (k, path) in args[i + 1..].iter().enumerate() {
            let Some(item) = std::fs::read_to_string(path).ok().and_then(|t| parser::parse(&t)) else {
                eprintln!("no item in {path}");
                continue;
            };
            if k > 0 {
                std::thread::sleep(std::time::Duration::from_secs(12));
            }
            let r = pricing::price_check(item, &mut n, &league, Some(&t));
            println!("=== {path}\ntotal {}  basis: {}", r.total, r.basis);
            if let Some(e) = &r.estimate {
                println!("estimate fast {:.1} fair {:.1} high {:.1} ex, n {}, {}", e.fast, e.fair, e.high, e.n, e.confidence);
            }
            println!("note: {}", r.note);
            for l in &r.listings {
                println!("  {:>8.1} ex  sim {:.2}  {:<16} {}{}", l.exalted, l.sim, l.fit, if l.instant { "" } else { "in-person " }, if l.kept { String::new() } else { format!("[{}]", l.reason) });
            }
            for m in &r.mods {
                println!("MOD {:<50} {}", m.text, m.insight.clone().unwrap_or_default());
            }
            for x in &r.totals {
                println!("TOTAL {:<48} {}", x.text, x.insight);
            }
            for x in &r.missing {
                println!("MISSING {} ({} of {})", x.text, x.count, x.of);
            }
            if let Ok(dir) = std::env::var("EXILE_LENS_SAVE") {
                let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let _ = std::fs::write(format!("{dir}/{name}.json"), serde_json::to_string(&r).unwrap_or_default());
            }
            if r.note.contains("cooling down") {
                println!("STOP: the trade site asked for a pause, no further requests");
                break;
            }
        }
        return;
    }
    let cmd = args.first().map(|s| s.trim_start_matches('-').to_string());
    platform::main(cmd);
}
