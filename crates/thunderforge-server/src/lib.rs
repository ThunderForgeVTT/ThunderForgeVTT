//! The ThunderForge server, as a library.
//!
//! # Why this is a library and `apps/thunderforge` is the binary
//!
//! A system pack must be able to own the tables it writes and contribute its
//! own GraphQL (spec 032 FR-004, ADR-063). That means a pack crate has to
//! depend on this code — for `AppState`, `is_dm_of_world`,
//! `record_world_event_pg` and the shared models — and it could not, because this crate was
//! binary-only and nothing can depend on a binary.
//!
//! Inverting it costs almost nothing. The whole server-to-pack coupling was
//! seven `use <pack> as _;` lines and seven Cargo entries; those moved to
//! `apps/thunderforge`, the binary, which is the composition root: it links the packs,
//! merges their GraphQL into the roots, and runs `main`. Nothing here knows a
//! pack exists.
//!
//! See `specs/032-pack-architecture/research.md` § F-5.

// Same reason `main.rs` carries it: async-graphql's `MergedObject` dispatch
// nests one level deeper per merged root member, and the default 128-deep
// type-layout recursion limit is not enough for this many.
#![recursion_limit = "512"]

pub mod ability_vocabulary;
pub mod actor_affiliations;
pub mod actor_conditions;
pub mod adapters;
pub mod admin;
pub mod admin_overview;
pub mod assets_serve;
/// Spec 039 / ADR-076: what somebody agreed to, when, and to publish what.
pub mod attestation;
pub mod attributes;
pub mod auth;
pub mod auth_middleware;
pub mod background;
pub mod base_maps;
pub mod collections;
/// Spec 046: what a fight's turns do — hit points that change, and a turn
/// that holds a player to it.
pub mod combat;
/// Spec 049 / 050: a book that has been read in, and the account shelf it
/// sits on. Account-owned, never world-owned.
pub mod compendium;
pub mod config;
pub mod connection_refusals;
pub mod content;
pub mod content_patterns;
pub mod crypto;
pub mod db;
pub mod db_role;
pub mod db_types;
pub mod declared_values;
pub mod discord;
pub mod dndbeyond;
pub mod door_effects;
pub mod errors;
pub mod exploration;
pub mod feedback;
/// Spec 040 US5 / ADR-090: which GitHub application a subsystem acts as, at
/// two scales. The resolution half of `repo_host::scoped`, generalised —
/// `repo_host` talks to the host, this decides which credential it talks with.
pub mod github_apps;
pub mod graphql;
pub mod heroes;
pub mod image_generation;
pub mod image_upload_tickets;
pub mod instance_identity;
pub mod interaction;
pub mod interface_packs;
/// Spec 040 / ADR-088: the declaration list, and one precedence rule for
/// every instance setting.
/// Spec 039 / ADR-076: the prose this server serves, and the identity of its
/// words. Distinct from `legal_intake`, which is the takedown-notice surface.
pub mod legal;
pub mod legal_intake;
/// Spec 050 US3: the book list — the one link by which a world gets content
/// from an account's library, and the place account scope meets world scope.
/// Scene levels: moving a token between the floors of one scene.
pub mod level_travel;
pub mod library;
pub mod light_effects;
pub mod lore_events;
pub mod lore_kinds;
pub mod lore_sync;
/// Spec 040 US4: whether this instance can tell somebody something.
///
/// A transport behind a trait, a durable outbox nothing bypasses, and a
/// background sender modelled on `lore_sync::schedule`. An instance with no
/// mail configured runs, serves and plays — it holds messages rather than
/// discarding them (FR-015, FR-017).
pub mod mail;
pub mod map_import;
pub mod markdown;
pub mod mcp;
pub mod models;
pub mod moderation;
pub mod movement;
pub mod network;
pub mod notices;
/// Spec 106: objectives, rewards, the activity log and item origins.
pub mod objectives;
pub mod peer_signaling;
/// Spec 129: approved pictures of characters and places, to paint from.
pub mod picture_references;
/// Spec 036: which client of an account is at the table.
pub mod play_field;
/// Spec 051, ADR-100: an operator pauses a world's play, and no world role
/// can undo it.
pub mod play_pause;
/// Spec 039 US1/US3: the gate every publishing path passes before it mints a
/// share code. In the impl rather than the resolver — a policy enforced only in
/// a UI is a policy with a hole in it.
pub mod publishing;
pub mod pubsub;
/// Spec 041 FR-002: an `otpauth://` URI as a grid of dark/light modules, for
/// the enrolment screen to draw. A matrix and never markup — see the module
/// header for why a security screen is the last place for server-sent HTML.
pub mod qr;
/// Spec 040: what this instance cannot do given how it is configured, and
/// what to set. Derived from `settings::registry` on every read — never a
/// stored flag.
pub mod readiness;
pub mod repo_host;
pub mod resilience;
pub mod rolls;
pub mod rules;
pub mod scene_fingerprint;
pub mod scene_levels;
pub mod secret_sealer;
pub mod session;
pub mod settings;
pub mod sharing;
pub mod sheet;
pub mod sheet_import;
pub mod staged_content;
pub mod state;
pub mod static_files;
pub mod status_display;
pub mod storage;
pub mod systems;
pub mod telemetry;
#[cfg(test)]
pub mod test_packs;
// Spec 109: what values and errors look like through the driver, pinned
// before the cutover and kept through it.
#[cfg(test)]
mod db_parity_errors_tests;
#[cfg(test)]
mod db_parity_tests;
/// Shared database fixtures.
///
/// Compiled for this crate's own tests, and for anyone who turns on
/// `test-support` — which the system packs' dev-dependencies do, because a
/// pack that owns its tables tests them against a real database the same way
/// this crate always has.
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod turn_structure;
pub mod user_credentials;
pub mod users;
pub mod utils;
pub mod vision_profiles;
pub mod world;
pub mod world_events;
pub mod world_hooks;
pub mod world_system_settings;

/// Modules reach this as `crate::AppState`, which `main.rs` used to provide at
/// its own crate root.
pub use state::AppState;
