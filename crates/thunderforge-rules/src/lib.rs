//! Rules that act (spec 126): conditions, saves and damage traits as data.
//!
//! A game system declares in its manifest what each of its conditions does
//! (advantage, automatic failures, restrictions, speed, implied conditions,
//! damage traits, and the rule text the engine leaves to people), what a
//! critical hit is, how a save is rolled and how damage traits adjust damage.
//! Abilities and items carry a typed `rules` block (a save, its outcomes,
//! repeats, concentration, duration, a widened critical range). This crate
//! holds those shapes and the pure functions that apply them, so the server,
//! the browser and the test suite answer the same way.
//!
//! Nothing here names a system's concepts (ADR-060, FR-042): every reference
//! is to something the same manifest declares. Nothing here executes pack
//! code (ADR-029): a pack declares, this crate runs.

pub mod block;
pub mod conditions;
pub mod manifest;
pub mod saves;
pub mod status;
pub mod traits;
