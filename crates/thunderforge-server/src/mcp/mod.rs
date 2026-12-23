//! Spec 107: AI assistants through MCP.
//!
//! The generic part (an SDL in, MCP tools out, served by rmcp) lives in the
//! `thunderforge-mcp` crate. What is ThunderForge's own lives here: the
//! scopes a person grants, the one access gate, the grants a connection
//! carries, and (as the stories land) reach, the executor, provenance and
//! the OAuth stopgap.

pub mod access;
pub mod ai_tag;
pub mod audit;
pub mod branch_sites;
pub mod debug_mint;
pub mod directive;
pub mod ending;
pub mod executor;
pub mod grant;
pub mod import_link;
pub mod models;
pub mod mount;
pub mod oauth;
pub mod provenance;
pub mod provenance_extension;
pub mod rate;
pub mod reach;
pub mod scopes;
pub mod write_event_sight;

/// The generic half, for the app and its tests.
pub use thunderforge_mcp as tools;

#[cfg(test)]
#[path = "player_leak_tests.rs"]
mod player_leak_tests;

#[cfg(test)]
#[path = "confinement_tests.rs"]
mod confinement_tests;

#[cfg(test)]
#[path = "budget_tests.rs"]
mod budget_tests;

#[cfg(test)]
#[path = "staged_adopt_tests.rs"]
pub(crate) mod staged_adopt_tests;

#[cfg(test)]
#[path = "branch_sites_tests.rs"]
mod branch_sites_tests;

#[cfg(test)]
#[path = "connection_paths_tests.rs"]
mod connection_paths_tests;
