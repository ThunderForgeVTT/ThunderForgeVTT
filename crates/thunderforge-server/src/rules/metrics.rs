//! Spec 126 (R20, FR-044): what the instance counts about saves, offers and
//! rules coverage. Labels come from fixed lists, so no world, entry or
//! condition id, no name and no roll value is ever a label; anything off a
//! list counts as `other`.

use opentelemetry::KeyValue;

/// `thunderforge.saves` `outcome`.
pub const SAVE_OUTCOMES: &[&str] = &[
    "success",
    "failure",
    "auto_fail",
    "awaiting",
    "needs_modifier",
];

/// `thunderforge.offers` `kind`.
pub const OFFER_KINDS: &[&str] = &[
    "damage",
    "healing",
    "condition",
    "condition_end",
    "effect_end",
];

/// `thunderforge.offers` `decision`.
pub const OFFER_DECISIONS: &[&str] = &["made", "taken", "declined", "applied"];

/// `thunderforge.rules_coverage` `kind`.
pub const COVERAGE_KINDS: &[&str] = &["spell", "monster_ability", "item", "condition"];

/// `thunderforge.rules_coverage` `outcome`.
pub const COVERAGE_OUTCOMES: &[&str] = &["runs", "partly", "ruling"];

/// `value` if `list` holds it, else `other`.
pub fn bounded(value: &str, list: &[&'static str]) -> &'static str {
    list.iter()
        .find(|v| **v == value)
        .copied()
        .unwrap_or("other")
}

/// A save reached `outcome`.
pub fn save(outcome: &str) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.saves.add(
            1,
            &[KeyValue::new("outcome", bounded(outcome, SAVE_OUTCOMES))],
        );
    }
}

/// An offer of `kind` was `decision` (made, taken, declined, applied).
pub fn offer(kind: &str, decision: &str) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.offers.add(
            1,
            &[
                KeyValue::new("kind", bounded(kind, OFFER_KINDS)),
                KeyValue::new("decision", bounded(decision, OFFER_DECISIONS)),
            ],
        );
    }
}

/// The share (0 to 1) of a world's entries of `kind` with `outcome`.
pub fn coverage_share(kind: &str, outcome: &str, share: f64) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.rules_coverage.record(
            share.clamp(0.0, 1.0),
            &[
                KeyValue::new("kind", bounded(kind, COVERAGE_KINDS)),
                KeyValue::new("outcome", bounded(outcome, COVERAGE_OUTCOMES)),
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_off_its_list_is_other() {
        assert_eq!(bounded("success", SAVE_OUTCOMES), "success");
        assert_eq!(bounded("a goblin's name", SAVE_OUTCOMES), "other");
        assert_eq!(bounded("condition_end", OFFER_KINDS), "condition_end");
        assert_eq!(bounded("spell", COVERAGE_KINDS), "spell");
    }
}
