//! Spec 127 (US4, T040): hostile Markdown is refused or flattened within two
//! seconds, on the renderer and on the lore assistant's text path alike.
//!
//! Each case runs on its own thread with the server's worker stack (8 MiB,
//! `apps/thunderforge/src/main.rs`), not the test harness's, so a parse that
//! would overflow a worker overflows here too.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::graphql::lore_assistant_text::{Wanted, headings, section};

use super::render_to_safe_html;

const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;
const BUDGET: Duration = Duration::from_secs(2);

/// Runs `work` on a worker-sized stack and fails if it takes over two
/// seconds. Returns what it returned.
fn within_budget<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    thread::Builder::new()
        .name(name.to_owned())
        .stack_size(WORKER_STACK_BYTES)
        .spawn(move || {
            let _ = tx.send(work());
        })
        .expect("spawn");
    match rx.recv_timeout(BUDGET) {
        Ok(out) => out,
        Err(_) => panic!(
            "{name}: not done within {BUDGET:?} (waited {:?})",
            started.elapsed()
        ),
    }
}

fn nested_quotes() -> String {
    format!("{}deep\n", "> ".repeat(50_000))
}

fn nested_list_items() -> String {
    format!("{}deep\n", "- ".repeat(50_000))
}

fn open_brackets() -> String {
    "[".repeat(100_000)
}

/// 300 KiB of ordinary prose under a heading.
fn big_document() -> String {
    let mut doc = String::from("# Big\n\n");
    while doc.len() < 300 * 1024 {
        doc.push_str("A line of ordinary lore that goes on for a while.\n");
    }
    doc
}

fn assistant_paths(name: &str, doc: String) -> usize {
    within_budget(name, move || {
        let found = section(&doc, &Wanted::Text("deep".into()));
        assert!(found.is_ok(), "no heading reads `deep` twice");
        headings(&doc).len()
    })
}

#[test]
fn fifty_thousand_nested_block_quotes_are_flattened() {
    let html = within_budget("quotes", || render_to_safe_html(&nested_quotes()));
    let depth = html.matches("<blockquote>").count();
    assert!(
        depth <= 32,
        "block quotes past 32 are flattened, got {depth}"
    );
    assert!(html.contains("deep"), "the text survives flattening");
    assistant_paths("quotes-assistant", nested_quotes());
}

#[test]
fn fifty_thousand_nested_list_items_are_flattened() {
    let html = within_budget("lists", || render_to_safe_html(&nested_list_items()));
    let depth = html.matches("<ul>").count();
    assert!(depth <= 32, "lists past 32 are flattened, got {depth}");
    assert!(html.contains("deep"), "the text survives flattening");
    assistant_paths("lists-assistant", nested_list_items());
}

#[test]
fn a_hundred_thousand_open_brackets_render_in_time() {
    let html = within_budget("brackets", || render_to_safe_html(&open_brackets()));
    assert!(html.contains("[[["), "the brackets render as text");
    assistant_paths("brackets-assistant", open_brackets());
}

#[test]
fn a_document_over_256_kib_is_refused() {
    let html = within_budget("big", || render_to_safe_html(&big_document()));
    assert!(
        html.contains("larger than 256 KiB"),
        "the reader is told why: {}",
        &html[..html.len().min(200)]
    );
    assert!(
        !html.contains("ordinary lore"),
        "nothing of the refused text is rendered"
    );
    let found = within_budget("big-assistant", || {
        let doc = big_document();
        (
            section(&doc, &Wanted::Text("Big".into())),
            headings(&doc).len(),
        )
    });
    assert_eq!(
        found,
        (Ok(None), 0),
        "the assistant reads no headings from it"
    );
}

#[test]
fn a_document_at_the_budget_still_renders() {
    let mut doc = String::from("# Fits\n\n");
    while doc.len() + 52 <= 256 * 1024 {
        doc.push_str("A line of ordinary lore that goes on for a while.\n");
    }
    let html = within_budget("fits", move || render_to_safe_html(&doc));
    assert!(html.contains("ordinary lore"));
}

#[test]
fn thirty_two_levels_are_kept() {
    let doc = format!("{}kept\n", "> ".repeat(32));
    let html = render_to_safe_html(&doc);
    assert_eq!(html.matches("<blockquote>").count(), 32);
}
