//! Spec 125 T006 (research D9): the pure rules a shared request is admitted
//! by. No database.

use chrono::{Duration, TimeZone, Utc};

use super::rules::{self, Ask, CapCheck};
use super::{Approval, RunMode, Targets};

fn at(h: i64) -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 21, 0, 0, 0).unwrap() + Duration::hours(h)
}

#[test]
fn no_cap_is_never_reached() {
    let counted: Vec<_> = (0..50).map(at).collect();
    assert_eq!(
        rules::check_cap(None, &counted, at(50)),
        CapCheck::Within { remaining: None }
    );
}

#[test]
fn under_the_cap_says_how_many_remain() {
    let now = at(30);
    // Two in the last day, one older (does not count).
    let counted = vec![at(1), at(20), at(29)];
    assert_eq!(
        rules::check_cap(Some(3), &counted, now),
        CapCheck::Within { remaining: Some(1) }
    );
}

#[test]
fn the_cap_reached_says_when_it_resets() {
    let now = at(30);
    let counted = vec![at(10), at(20), at(29)];
    // The oldest counted request in the rolling day leaves it at 10 + 24 = 34.
    assert_eq!(
        rules::check_cap(Some(3), &counted, now),
        CapCheck::Reached {
            retry_after_seconds: 4 * 3600
        }
    );
}

#[test]
fn retry_after_is_the_oldest_counted_plus_a_day_less_now() {
    assert_eq!(rules::retry_after(at(10), at(30)), Duration::hours(4));
    // Never less than a second.
    assert_eq!(rules::retry_after(at(0), at(30)), Duration::seconds(1));
}

#[test]
fn own_characters_admits_the_portrait_and_token_of_a_claimed_actor_only() {
    let mine = |role| Ask {
        target_kind: "actor",
        role: Some(role),
        claimed_by_asker: true,
    };
    assert_eq!(
        rules::target_allowed(Targets::OwnCharacters, &mine("portrait")),
        Ok(())
    );
    assert_eq!(
        rules::target_allowed(Targets::OwnCharacters, &mine("token")),
        Ok(())
    );
    let not_mine = Ask {
        target_kind: "actor",
        role: Some("portrait"),
        claimed_by_asker: false,
    };
    let lore = Ask {
        target_kind: "lore_entry",
        role: Some("cover"),
        claimed_by_asker: false,
    };
    let world = Ask {
        target_kind: "world",
        role: Some("header"),
        claimed_by_asker: false,
    };
    for ask in [not_mine, lore, world] {
        let refused = rules::target_allowed(Targets::OwnCharacters, &ask).unwrap_err();
        assert!(
            refused.contains("your own characters' portraits and tokens"),
            "names what may be asked for: {refused}"
        );
    }
}

#[test]
fn what_they_may_change_admits_everything_spec_112_admitted() {
    for (kind, role) in [
        ("actor", Some("portrait")),
        ("lore_entry", Some("cover")),
        ("world", Some("header")),
        ("scene", None),
    ] {
        let ask = Ask {
            target_kind: kind,
            role,
            claimed_by_asker: false,
        };
        assert_eq!(
            rules::target_allowed(Targets::WhatTheyMayChange, &ask),
            Ok(())
        );
    }
}

#[test]
fn approval_routing_follows_the_run_mode() {
    assert_eq!(
        rules::approval_for(RunMode::WaitsForApproval),
        Approval::Awaiting
    );
    assert_eq!(rules::approval_for(RunMode::AtOnce), Approval::NotNeeded);
}
