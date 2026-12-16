//! A table for the fight's server tests (spec 046 T058–T060): a Game Master,
//! a player with Aria, a second player with nobody, a goblin copy, an ogre,
//! weapons that always hit or always miss, and helpers to start a fight.
//!
//! Committed rather than inside a test transaction, as `hit_points_tests`
//! does: locks and "once only" are claims about separate connections.

use rand::SeedableRng;
use uuid::Uuid;

/// The fixtures themselves, on the sqlx test connection.
#[path = "fixtures_pg_tests.rs"]
pub mod pg;

pub const SYSTEMS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems");

pub const ARIA_HP: i32 = 16;
pub const ARIA_AC: i32 = 14;
pub const GOBLIN_HP: i32 = 7;
pub const GOBLIN_AC: i32 = 13;
pub const OGRE_HP: i32 = 59;
pub const OGRE_AC: i32 = 11;
/// The name the Game Master hides in the redaction tests.
pub const OGRE_NAME: &str = "Grukk the Ogre";

pub struct FightTable {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub gm: Uuid,
    pub player: Uuid,
    /// A member who controls nothing.
    pub stranger: Uuid,
    pub aria_actor: Uuid,
    pub aria: Uuid,
    pub goblin_actor: Uuid,
    pub goblin: Uuid,
    pub ogre_actor: Uuid,
    pub ogre: Uuid,
    /// Aria's: `1d20+100` to hit, `5` damage.
    pub longsword: Uuid,
    /// Aria's: `1d20-100` to hit — never lands.
    pub whiff: Uuid,
    /// The ogre's: `1d20+100` to hit, `9` damage.
    pub greatclub: Uuid,
}

pub fn rng() -> rand::rngs::StdRng {
    rand::rngs::StdRng::seed_from_u64(46)
}
