//! The companion's counts (spec 123 T048, FR-081, constitution VII): posts
//! by kind and outcome (`sent`, `dropped` after its retries, `undeliverable`
//! for a direct message Discord refused, `stale` for one older than the
//! catch-up window). Exported under `thunderforge-discord` by the app, never
//! with a Discord id, name, channel, world or message.

use std::sync::OnceLock;

use opentelemetry::KeyValue;
use opentelemetry::metrics::Counter;
use thunderforge_discord_protocol::PostKind;
use thunderforge_telemetry_policy::INSTRUMENTS;

const POSTS: &str = "thunderforge.discord.posts";

/// The attribute keys this module may send, and nothing else.
pub const ALLOWED: &[&str] = &["kind", "outcome"];

/// How a post ended in the companion.
pub const OUTCOMES: &[&str] = &["sent", "dropped", "undeliverable", "stale"];

fn posts() -> &'static Counter<u64> {
    static C: OnceLock<Counter<u64>> = OnceLock::new();
    C.get_or_init(|| {
        let unit = INSTRUMENTS
            .iter()
            .find(|(n, _, _)| *n == POSTS)
            .map_or("{post}", |(_, _, u)| *u);
        opentelemetry::global::meter("thunderforge-discord")
            .u64_counter(POSTS)
            .with_unit(unit)
            .with_description("Discord posts by kind and how they ended")
            .build()
    })
}

pub fn post_attributes(kind: Option<PostKind>, outcome: &'static str) -> [KeyValue; 2] {
    [
        KeyValue::new("kind", kind.map_or("unknown", PostKind::as_str)),
        KeyValue::new("outcome", outcome),
    ]
}

/// One post, by its kind and one of [`OUTCOMES`].
pub fn post(kind: Option<PostKind>, outcome: &'static str) {
    debug_assert!(OUTCOMES.contains(&outcome), "{outcome}");
    posts().add(1, &post_attributes(kind, outcome));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allowed_attributes_are_sent() {
        for kv in post_attributes(Some(PostKind::Invite), "undeliverable") {
            assert!(ALLOWED.contains(&kv.key.as_str()), "{}", kv.key);
            assert!(
                thunderforge_telemetry_policy::attribute_allowed(
                    "thunderforge-discord",
                    thunderforge_telemetry_policy::Place::DataPoint,
                    kv.key.as_str()
                ),
                "{} is not in the policy",
                kv.key
            );
        }
    }

    #[test]
    fn the_counter_is_a_policy_instrument() {
        assert!(thunderforge_telemetry_policy::metric_allowed(POSTS));
    }
}
