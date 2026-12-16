//! Spec 106: objectives, rewards and where things came from.
//!
//! The Game Master writes objectives with sub-tasks, shows them to the
//! party or to chosen characters through spec 105's reveals, settles their
//! progress, and grants rewards that the server applies and records. Every
//! step is logged; every inventory arrival records where it came from.
//!
//! Nothing here acts as a Game Master (FR-038): no function settles,
//! suggests or grants on its own. The GraphQL layer checks who is asking;
//! these modules hold the rules.

pub mod grant;
pub(crate) mod links_pg;
pub mod log;
pub mod manifest;
pub mod models;
pub mod rewards;
pub mod store;
pub mod tracing;

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;

#[cfg(test)]
#[path = "log_tests.rs"]
mod log_tests;

#[cfg(test)]
#[path = "links_tests.rs"]
mod links_tests;
