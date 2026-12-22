//! The server's side of the Discord companion (spec 123).
//!
//! The companion is a separate program holding the bot token (FR-002,
//! FR-003). It and the server meet only in Postgres (FR-010,
//! `contracts/companion.md` section 2):
//!
//! - the companion writes `discord_requests`; [`requests`] decides each one
//!   with the linked person's own rights and writes its outcome;
//! - [`posts`] queues what a world's channel should hear, rendered as a
//!   player of the world sees it;
//! - [`identity`] is who a Discord account is here.
//!
//! The server hears of a new request on its one listener connection
//! (`network::listener`, AGENTS.md), never a second one. Everything is behind
//! `feature.discord_companion`: with it off, every request is refused with
//! `feature_off` and nothing is posted.

use thunderforge_discord_protocol::{Outcome, RefusalReason};

pub mod companion;
pub mod graphql;
pub mod identity;
mod invite_join;
pub mod invites;
pub mod link;
pub mod post_choices;
pub mod post_sources;
pub mod posts;
pub mod registration;
mod registration_requests;
pub mod requests;
pub mod role_limits;
pub mod rolls;
pub mod sessions;
pub mod telemetry;

#[cfg(test)]
mod companion_state_tests;
#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod identity_tests;
#[cfg(test)]
mod invite_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod post_tests;
#[cfg(test)]
mod posts_tests;
#[cfg(test)]
mod registration_discord_tests;
#[cfg(test)]
mod registration_tests;
#[cfg(test)]
mod requests_tests;
#[cfg(test)]
mod role_limit_tests;
#[cfg(test)]
mod role_tests;
#[cfg(test)]
mod roll_tests;
#[cfg(test)]
mod table_tests;

/// Why a request was not done: a fixed reason the person is told, or a
/// failure on the server (told as `unavailable`, logged here).
#[derive(Debug)]
pub enum Refusal {
    Refused(RefusalReason),
    /// Refused, in words the deciding code chose (player-safe: the app's
    /// own refusal for the same action).
    Said(RefusalReason, String),
    Failed(sqlx::Error),
}

impl From<sqlx::Error> for Refusal {
    fn from(e: sqlx::Error) -> Self {
        Refusal::Failed(e)
    }
}

impl From<RefusalReason> for Refusal {
    fn from(reason: RefusalReason) -> Self {
        Refusal::Refused(reason)
    }
}

impl Refusal {
    /// What the person is told.
    pub fn into_outcome(self) -> Outcome {
        match self {
            Refusal::Refused(reason) => Outcome::refused(reason),
            Refusal::Said(reason, text) => Outcome::refused_saying(reason, text),
            Refusal::Failed(e) => {
                tracing::warn!(error = %e, "a Discord request failed on the server");
                Outcome::refused(RefusalReason::Unavailable)
            }
        }
    }
}
