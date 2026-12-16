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
mod icons;
#[cfg(unix)]
mod input;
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
    let cmd = args.first().map(|s| s.trim_start_matches('-').to_string());
    platform::main(cmd);
}
