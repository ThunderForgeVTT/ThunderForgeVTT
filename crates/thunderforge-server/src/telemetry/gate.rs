//! The admin switch's gate (spec 115, ADR-124, Constitution VII 1.8.0).
//!
//! Exporters are installed once at start, as ADR-114 decided. This gate sits
//! in front of them: while it is closed every batch is dropped and the served
//! `/telemetry.json` says off, so the browser's next page loads no telemetry
//! code. It only ever narrows what the environment allows: with
//! `TELEMETRY=false` nothing is installed and this gate has nothing to guard.
//!
//! It follows the `telemetry.enabled` setting: read once settings can be read,
//! set at once after an administrator writes it, and re-read every minute so
//! other replicas follow.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::settings::resolver::Settings;
use crate::settings::validate::parse_bool;
use crate::state::AppState;

/// The setting this gate follows.
pub const SWITCH_KEY: &str = "telemetry.enabled";

static OPEN: AtomicBool = AtomicBool::new(true);

/// Whether telemetry may leave the process right now.
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

pub fn set_open(open: bool) {
    OPEN.store(open, Ordering::Relaxed);
}

/// What the switch says, given resolved settings. Unset reads as its default,
/// on.
pub fn switch_on(settings: &Settings) -> bool {
    settings
        .value(SWITCH_KEY)
        .and_then(parse_bool)
        .unwrap_or(true)
}

/// Follow the setting: once now, then every 60 seconds.
///
/// Spec 127 US6: a supervised periodic loop.
pub fn spawn_follower(state: AppState) {
    crate::background::spawn_periodic(
        crate::resilience::supervisor::LoopName::TelemetryGate,
        Duration::from_secs(60),
        move || {
            let state = state.clone();
            async move {
                if let Ok(settings) = crate::settings::resolve_all(&state).await {
                    set_open(switch_on(&settings));
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_reads_on() {
        assert!(switch_on(&Settings::default()));
    }
}
