//! Spec 112 (R13): what the instance counts about image generation. Labels
//! come from fixed lists, so no description, seed, key, name or id is ever
//! a label; anything off a list counts as `other`.

use std::sync::atomic::{AtomicI64, Ordering};

use opentelemetry::KeyValue;

/// Jobs waiting or running, as the sweep last counted them.
pub static IN_FLIGHT: AtomicI64 = AtomicI64::new(0);
/// Worker keys seen within the connected window, as the sweep last counted.
pub static WORKERS_CONNECTED: AtomicI64 = AtomicI64::new(0);

const OUTCOMES: &[&str] = &[
    "finished",
    "accepted",
    "discarded",
    "expired",
    "failed",
    "timed_out",
    "cancelled",
    "interrupted",
    "declined",
    "lapsed",
];

const REASONS: &[&str] = &[
    "generator_unreachable",
    "workflow_refused",
    "out_of_memory",
    "bad_output",
    "unusable_picture",
    "timeout",
    "worker_silent",
    "not_claimed",
    "cancelled",
    "declined",
    "lapsed",
    "sharing_stopped",
    "reference_unavailable",
];

const REFUSALS: &[&str] = &[
    "FEATURE_OFF",
    "NO_GENERATOR_CONNECTED",
    "GENERATOR_BUSY",
    "ALREADY_GENERATING",
    "DAILY_LIMIT",
    "PROMPT_INVALID",
    "PROMPT_REFUSED",
    "BAD_TARGET",
    "FORBIDDEN",
    // Spec 125: refusals of a request through a share.
    "NOT_FOUND",
    "SHARING_OFF",
    "SHARE_PAUSED",
    "SHARE_TARGET",
    "SHARED_GENERATOR_OFFLINE",
    "SHARE_DAILY_CAP",
];

fn bounded(value: &str, list: &[&'static str]) -> &'static str {
    list.iter()
        .find(|v| **v == value)
        .copied()
        .unwrap_or("other")
}

/// A job reached `outcome`, for `reason` when it failed.
pub fn job(outcome: &str, reason: Option<&str>) {
    jobs(outcome, reason, 1);
}

/// `count` jobs reached `outcome` at once (the sweep).
pub fn jobs(outcome: &str, reason: Option<&str>, count: u64) {
    if count == 0 {
        return;
    }
    if let Some(r) = crate::telemetry::instruments::recorders() {
        let mut labels = vec![KeyValue::new("outcome", bounded(outcome, OUTCOMES))];
        if let Some(reason) = reason {
            labels.push(KeyValue::new("reason", bounded(reason, REASONS)));
        }
        r.image_generation_jobs.add(count, &labels);
    }
}

/// How long a job took from asking to its picture (or its end).
pub fn duration(outcome: &str, seconds: f64) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.image_generation_duration.record(
            seconds.max(0.0),
            &[KeyValue::new("outcome", bounded(outcome, OUTCOMES))],
        );
    }
}

/// A request turned away, by its refusal code.
pub fn refused(code: &str) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.image_generation_refusals
            .add(1, &[KeyValue::new("reason", bounded(code, REFUSALS))]);
    }
}

pub fn set_in_flight(n: i64) {
    IN_FLIGHT.store(n, Ordering::Relaxed);
}

pub fn set_workers_connected(n: i64) {
    WORKERS_CONNECTED.store(n, Ordering::Relaxed);
}

#[cfg(test)]
mod unit {
    #[test]
    fn a_label_off_its_list_is_other() {
        assert_eq!(super::bounded("finished", super::OUTCOMES), "finished");
        assert_eq!(super::bounded("a knight", super::OUTCOMES), "other");
        assert_eq!(
            super::bounded("01a28634-ba1d", super::REFUSALS),
            "other",
            "never an id"
        );
    }
}
