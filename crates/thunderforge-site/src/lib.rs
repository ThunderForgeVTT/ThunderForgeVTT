//! Serving a built client (spec 130, ADR-130).
//!
//! The game server and the homepage server both serve the demo, both tell
//! browsers where telemetry goes, and both keep hashed files for good. Those
//! rules are written once, here, so the two can never drift apart.
//!
//! Nothing here knows an application's state, settings store or feature
//! flags. What only one server has (the admin switch, the demo's feature
//! flag) that server passes in or layers on.

pub mod browser_telemetry;
pub mod caching;
pub mod demo;
pub mod restrictions;
pub mod served_config;
