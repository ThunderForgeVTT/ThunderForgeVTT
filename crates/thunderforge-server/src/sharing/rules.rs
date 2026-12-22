//! Spec 125 (research D9): the rules a shared request is admitted by, as
//! plain values: the daily cap, the target scope and approval routing.

use chrono::{DateTime, Duration, Utc};

use super::{Approval, RunMode, Targets};

/// What a member may ask for through an own-characters share, in the
/// refusal's words.
pub const OWN_CHARACTERS_WORDS: &str = "your own characters' portraits and tokens";

/// Where a request stands against the share's per-member daily cap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapCheck {
    /// Under it: how many remain today (`None` with no cap).
    Within { remaining: Option<i64> },
    /// At it: when the oldest counted request leaves the rolling day.
    Reached { retry_after_seconds: i64 },
}

/// The cap, given when each of the member's requests through the share
/// that still count was made. Only those in the rolling day count.
pub fn check_cap(
    daily_cap: Option<i32>,
    counted: &[DateTime<Utc>],
    now: DateTime<Utc>,
) -> CapCheck {
    let Some(cap) = daily_cap else {
        return CapCheck::Within { remaining: None };
    };
    let day_ago = now - Duration::days(1);
    let mut today: Vec<DateTime<Utc>> = counted.iter().copied().filter(|t| *t > day_ago).collect();
    let cap = i64::from(cap.max(0));
    let used = today.len() as i64;
    if used < cap {
        return CapCheck::Within {
            remaining: Some(cap - used),
        };
    }
    today.sort();
    // The cap frees a place when enough of the oldest have left the day
    // that fewer than `cap` remain.
    let frees = today[(used - cap) as usize];
    CapCheck::Reached {
        retry_after_seconds: retry_after(frees, now).num_seconds(),
    }
}

/// How long until a request made at `oldest_counted` leaves the rolling day.
/// Never less than a second.
pub fn retry_after(oldest_counted: DateTime<Utc>, now: DateTime<Utc>) -> Duration {
    (oldest_counted + Duration::days(1) - now).max(Duration::seconds(1))
}

/// What a request asks for, as the target scope sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask<'a> {
    /// `actor`, `lore_entry`, `world` or `scene`.
    pub target_kind: &'a str,
    pub role: Option<&'a str>,
    /// An actor the asker has claimed in the share's world.
    pub claimed_by_asker: bool,
}

/// Whether the share's target scope admits the request; the refusal names
/// what may be asked for.
pub fn target_allowed(targets: Targets, ask: &Ask<'_>) -> Result<(), String> {
    match targets {
        Targets::WhatTheyMayChange => Ok(()),
        Targets::OwnCharacters => {
            let own = ask.target_kind == "actor"
                && ask.claimed_by_asker
                && matches!(ask.role, Some("portrait") | Some("token"));
            if own {
                Ok(())
            } else {
                Err(format!(
                    "This generator is shared for {OWN_CHARACTERS_WORDS} only."
                ))
            }
        }
    }
}

/// How a request through a share in `run_mode` starts.
pub fn approval_for(run_mode: RunMode) -> Approval {
    match run_mode {
        RunMode::AtOnce => Approval::NotNeeded,
        RunMode::WaitsForApproval => Approval::Awaiting,
    }
}
