//! A fight that resolves (spec 046).
//!
//! The rules of a fight live here rather than in `graphql/mutations_combat.rs`,
//! which is the initiative tracker: who is in the fight and whose turn it is.
//! This module is what those turns *do* — hit points that change, a turn that
//! holds a player to it, an attack aimed at something and the offer its damage
//! becomes — and the GraphQL resolvers call into it.
//!
//! Shared code names no system's fields (contract M5). Everything a rule needs
//! to know about a system it reads from the pack's `combat` block through
//! [`manifest`].

pub mod attack;
pub mod attack_fields;
pub(crate) mod attack_hit;
pub(crate) mod attack_reroll;
pub mod budget;
pub mod controllers;
pub mod effects;
pub mod hit_points;
pub mod item_properties;
pub mod lair;
pub mod legendary;
pub mod manifest;
pub mod offers;
pub mod reach;
pub mod records;
pub mod redaction;
pub mod save;
pub mod size;
pub mod traits;
pub mod turn;
pub mod weapon;

/// A table for the fight's tests. A `_tests.rs` file because it names a game
/// system, which only tests may (`check-system-registry.mjs`).
#[cfg(test)]
#[path = "fixtures_tests.rs"]
pub(crate) mod fixtures;

/// Spec 109 T043: the hottest combat mutations on a pool of one connection.
#[cfg(test)]
mod pool_of_one_tests;

/// Spec 126 T020: an attack reads both sides' conditions.
#[cfg(test)]
mod attack_conditions_tests;

/// Spec 126 T023: critical hits and the world's critical damage mode.
#[cfg(test)]
mod critical_tests;

/// Spec 084 US1: advantage on an attack's to-hit.
#[cfg(test)]
mod attack_facets_tests;

/// Spec 079 US3: a scripted fight through the server and through the crate.
#[cfg(test)]
#[path = "parity_tests.rs"]
mod parity_tests;

#[cfg(test)]
pub(crate) mod save_tests;

#[cfg(test)]
mod effects_tests;

#[cfg(test)]
mod save_perf_tests;

/// Spec 126 T075: damage adjusted per typed part by the target's traits.
#[cfg(test)]
mod traits_tests;
