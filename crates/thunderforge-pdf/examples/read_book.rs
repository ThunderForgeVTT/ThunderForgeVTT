//! Read a whole book with a system's manifest and print what the import
//! reader finds, as JSON on stdout (spec 126 T067):
//!
//!     cargo run -p thunderforge-pdf --example read_book -- <pdf> <system.json>
//!
//! Every entry the manifest's `contentPatterns` find, the rules its kind's
//! `rulesPhrases` read from it (`rules_of_entry`, what an import stores), and
//! each text field split by the manifest's vocabularies (`read_traits`). It
//! names no system: a pack's own script decides what to keep.

#![allow(clippy::print_stdout)] // a command-line tool: its output is the point

use serde_json::{Map, Value, json};
use thunderforge_canvas_core::content_patterns::ContentPatterns;
use thunderforge_content::phrases::{read_traits, rules_of_entry};

fn main() {
    let mut args = std::env::args().skip(1);
    let pdf = args.next().expect("usage: read_book <pdf> <system.json>");
    let manifest_path = args.next().expect("usage: read_book <pdf> <system.json>");

    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(&manifest_path).expect("the manifest can be read"),
    )
    .expect("the manifest is JSON");
    let declared: ContentPatterns = serde_json::from_value(json!({
        "patterns": manifest.get("contentPatterns").cloned().unwrap_or(json!([]))
    }))
    .expect("the manifest's contentPatterns");

    let bytes = std::fs::read(&pdf).expect("the book can be read");
    let document = thunderforge_pdf::Document::from_bytes(&bytes).expect("the book opens");
    let pages = u32::try_from(document.page_count()).unwrap_or(u32::MAX);
    let (lines, silent) = thunderforge_pdf::book::source_lines(&document, 1, pages);
    let entries = thunderforge_pdf::book::entries(&lines, &declared);
    eprintln!(
        "{} pages ({silent} silent), {} lines, {} entries",
        pages,
        lines.len(),
        entries.len()
    );

    let out: Vec<Value> = entries
        .iter()
        .map(|entry| {
            let mut traits = Map::new();
            for (key, value) in &entry.values {
                if let Some(text) = value.text() {
                    let split = read_traits(text, &manifest);
                    traits.insert(
                        key.clone(),
                        json!({
                            "damageTypes": split.damage_types,
                            "conditions": split.conditions,
                            "unknown": split.unknown,
                        }),
                    );
                }
            }
            json!({
                "entry": entry,
                "rules": rules_of_entry(entry, &manifest),
                "traits": traits,
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string(&json!({ "pages": pages, "entries": out })).expect("serialisable")
    );
}
