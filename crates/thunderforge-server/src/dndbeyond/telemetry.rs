//! Counts for D&D Beyond import (spec 118 FR-018, FR-124, constitution VII):
//! the outcome, a reason code, whether a session was used. Never a link,
//! character id, username or session.

use std::sync::OnceLock;

use opentelemetry::KeyValue;
use opentelemetry::metrics::Counter;

fn jobs() -> &'static Counter<u64> {
    static C: OnceLock<Counter<u64>> = OnceLock::new();
    C.get_or_init(|| {
        opentelemetry::global::meter("thunderforge")
            .u64_counter("thunderforge.dndbeyond_import.jobs")
            .with_description("D&D Beyond import jobs, by how they ended")
            .build()
    })
}

fn sessions() -> &'static Counter<u64> {
    static C: OnceLock<Counter<u64>> = OnceLock::new();
    C.get_or_init(|| {
        opentelemetry::global::meter("thunderforge")
            .u64_counter("thunderforge.dndbeyond_import.sessions")
            .with_description("D&D Beyond sign-ins saved, removed, used and refused")
            .build()
    })
}

/// The attribute keys this module may send, and nothing else.
pub const ALLOWED: &[&str] = &["outcome", "reason", "used_session", "event"];

pub fn job_attributes(outcome: &str, reason: Option<&str>, used_session: bool) -> Vec<KeyValue> {
    let mut attrs = vec![
        KeyValue::new("outcome", outcome.to_string()),
        KeyValue::new("used_session", used_session),
    ];
    if let Some(reason) = reason {
        attrs.push(KeyValue::new("reason", reason.to_string()));
    }
    attrs
}

pub fn job_ended(outcome: &str, reason: Option<&str>, used_session: bool) {
    jobs().add(1, &job_attributes(outcome, reason, used_session));
}

/// `saved`, `removed`, `used` or `refused`.
pub fn session_event(event: &'static str) {
    sessions().add(1, &[KeyValue::new("event", event)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allowed_attributes_are_sent() {
        for kv in job_attributes("failed", Some("NOT_FOUND"), true) {
            assert!(ALLOWED.contains(&kv.key.as_str()), "{}", kv.key);
        }
    }
}
