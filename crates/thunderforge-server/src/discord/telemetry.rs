//! Counts for the Discord companion's work on the server (spec 123 T048,
//! FR-081, constitution VII): requests by kind and outcome, posts queued by
//! kind, registrations by event. Never a Discord id, name, channel, world or
//! message: every value is a fixed name from the protocol crate.

use opentelemetry::KeyValue;
use thunderforge_discord_protocol::{Outcome, OutcomeResult, PostKind, RequestKind};

/// The attribute keys this module may send, and nothing else.
pub const ALLOWED: &[&str] = &["kind", "outcome", "reason", "event"];

/// A stored request kind, or `unknown` for one this build does not name.
fn request_kind(kind: &str) -> &'static str {
    RequestKind::parse(kind).map_or("unknown", RequestKind::as_str)
}

pub fn request_attributes(kind: &str, outcome: &Outcome) -> Vec<KeyValue> {
    let mut attrs = vec![KeyValue::new("kind", request_kind(kind))];
    match outcome.result {
        OutcomeResult::Done => attrs.push(KeyValue::new("outcome", "done")),
        OutcomeResult::Refused => {
            attrs.push(KeyValue::new("outcome", "refused"));
            if let Some(reason) = outcome.reason {
                attrs.push(KeyValue::new("reason", reason.as_str()));
            }
        }
    }
    attrs
}

/// A request decided, by its kind and how it ended.
pub fn request_decided(kind: &str, outcome: &Outcome) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.discord_requests
            .add(1, &request_attributes(kind, outcome));
    }
}

/// A post queued for the companion (`queued`), or not, because the world
/// chose not to post that kind (`not_chosen`).
pub fn post(kind: PostKind, outcome: &'static str) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.discord_posts.add(
            1,
            &[
                KeyValue::new("kind", kind.as_str()),
                KeyValue::new("outcome", outcome),
            ],
        );
    }
}

/// `registered` or `unregistered`.
pub fn registration(event: &'static str) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.discord_registrations
            .add(1, &[KeyValue::new("event", event)]);
    }
}

#[cfg(test)]
mod tests {
    use thunderforge_discord_protocol::RefusalReason;

    use super::*;

    #[test]
    fn only_allowed_attributes_are_sent() {
        for outcome in [
            Outcome::refused(RefusalReason::NotLinked),
            Outcome::refused(RefusalReason::FeatureOff),
        ] {
            for kv in request_attributes("roll", &outcome) {
                assert!(ALLOWED.contains(&kv.key.as_str()), "{}", kv.key);
                assert!(
                    thunderforge_telemetry_policy::SERVER_METRIC_ATTRIBUTES
                        .contains(&kv.key.as_str()),
                    "{} is not in the policy",
                    kv.key
                );
            }
        }
    }

    #[test]
    fn a_kind_this_build_does_not_name_is_unknown() {
        let attrs = request_attributes(
            "a world's name",
            &Outcome::refused(RefusalReason::UnknownKind),
        );
        assert_eq!(attrs[0].value.as_str(), "unknown");
    }
}
