//! The Discord companion (spec 123): an optional program, deployed beside a
//! ThunderForge instance, that connects it to Discord servers.
//!
//! It holds the Discord application's credentials (FR-003) and speaks to the
//! server only through Postgres (FR-010): it writes requests and relays the
//! server's outcomes and posts. It decides nothing (FR-072).
//!
//! - [`gateway`]: the Discord side, as a trait; [`twilight`] does it for
//!   real, [`fake`] records it for tests.
//! - [`db`]: the Postgres side, as the `thunderforge_discord` role.
//! - [`relay`]: interactions to requests to replies; posts to channels.
//! - [`commands`]: the slash commands and the request each becomes.

pub mod commands;
pub mod db;
pub mod fake;
pub mod gateway;
pub mod relay;
pub mod telemetry;
pub mod twilight;

#[cfg(test)]
mod invite_tests;
#[cfg(test)]
mod registration_tests;
#[cfg(test)]
mod relay_tests;
#[cfg(test)]
mod test_db;
