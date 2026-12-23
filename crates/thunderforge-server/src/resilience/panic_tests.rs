//! Spec 127 T007: a panic inside `Contained` is an error for that future
//! alone, logged once with its surface and location, and counted.

use std::fmt;

use tracing::Level;

use super::panic::{Contained, Surface, install_hook, panic_count};
use super::test_capture::Capture;

/// Runs `fut` on a current-thread runtime with `capture` as the subscriber,
/// so the hook's event (emitted on the panicking thread) is captured.
fn run_captured<F: std::future::Future>(capture: &Capture, fut: F) -> F::Output {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    tracing::subscriber::with_default(capture.subscriber(), || rt.block_on(fut))
}

fn panics_logged(capture: &Capture) -> Vec<super::test_capture::Captured> {
    capture
        .events()
        .into_iter()
        .filter(|e| e.message().contains("panic contained"))
        .collect()
}

#[test]
fn a_panic_inside_contained_is_an_error_logged_once_with_surface_and_location() {
    let _lock = super::counter_test_lock();
    install_hook();
    let capture = Capture::default();
    let before = panic_count(Surface::Graphql);
    let out = run_captured(&capture, async {
        Contained::new(Surface::Graphql, async {
            if true {
                panic!("resolver blew up");
            }
            7
        })
        .await
    });
    assert!(out.is_err(), "the panic is an error, not an unwind");
    let logged = panics_logged(&capture);
    assert_eq!(logged.len(), 1, "logged exactly once: {logged:?}");
    let event = &logged[0];
    assert_eq!(event.level, Level::ERROR);
    assert_eq!(event.field("surface"), Some("graphql"));
    let location = event.field("location").expect("location");
    assert!(
        location.starts_with("crates/thunderforge-server/src/resilience/panic_tests.rs:")
            || location.contains("panic_tests.rs:"),
        "file:line, got {location}"
    );
    assert!(event.message().contains("resolver blew up"));
    assert_eq!(panic_count(Surface::Graphql), before + 1);
}

#[test]
fn a_future_that_does_not_panic_passes_its_output_through() {
    let capture = Capture::default();
    let out = run_captured(&capture, Contained::new(Surface::Http, async { 7 }));
    assert_eq!(out.ok(), Some(7));
}

#[test]
fn with_no_wrapper_the_surface_is_other() {
    let _lock = super::counter_test_lock();
    install_hook();
    let capture = Capture::default();
    let before = panic_count(Surface::Other);
    tracing::subscriber::with_default(capture.subscriber(), || {
        let _ = std::panic::catch_unwind(|| panic!("bare"));
    });
    let logged = panics_logged(&capture);
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].field("surface"), Some("other"));
    // At least: another test's stray panic may count as `other` too.
    assert!(panic_count(Surface::Other) > before);
}

#[test]
fn a_panic_whose_payload_is_not_a_string_logs_a_fixed_message() {
    let _lock = super::counter_test_lock();
    install_hook();
    let capture = Capture::default();
    let _ = run_captured(
        &capture,
        Contained::new(Surface::Mcp, async { std::panic::panic_any(42_u32) }),
    );
    let logged = panics_logged(&capture);
    assert_eq!(logged.len(), 1);
    assert!(
        logged[0].message().contains("non-string panic payload"),
        "{:?}",
        logged[0]
    );
}

/// A payload whose `Display` panics: the hook must never format it.
struct Treacherous;

impl fmt::Display for Treacherous {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        panic!("formatting this panics")
    }
}

impl fmt::Debug for Treacherous {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        panic!("formatting this panics")
    }
}

#[test]
fn the_hook_never_panics_on_a_payload_whose_display_panics() {
    let _lock = super::counter_test_lock();
    install_hook();
    let capture = Capture::default();
    let before = panic_count(Surface::Websocket);
    let out = run_captured(
        &capture,
        Contained::new(Surface::Websocket, async {
            std::panic::panic_any(Treacherous)
        }),
    );
    assert!(out.is_err());
    assert_eq!(panics_logged(&capture).len(), 1);
    assert_eq!(panic_count(Surface::Websocket), before + 1);
}

#[test]
fn the_message_passes_through_redaction() {
    let _lock = super::counter_test_lock();
    install_hook();
    let capture = Capture::default();
    let _ = run_captured(
        &capture,
        Contained::new(Surface::Http, async {
            panic!("lookup failed for someone@example.com")
        }),
    );
    let logged = panics_logged(&capture);
    assert_eq!(logged.len(), 1);
    assert!(
        !logged[0].message().contains("someone@example.com"),
        "an email never reaches the log: {:?}",
        logged[0]
    );
}

#[test]
fn surfaces_have_their_fixed_labels() {
    let labels: Vec<&str> = Surface::ALL.iter().map(|s| s.as_str()).collect();
    assert_eq!(
        labels,
        [
            "http",
            "graphql",
            "websocket",
            "mcp",
            "background",
            "blocking",
            "other"
        ]
    );
}
