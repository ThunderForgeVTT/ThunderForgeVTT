//! What the Game Master has shown players (spec 105, US4).
//!
//! A reveal shows one NPC or one lore entry either to **the party** (every
//! member of the world, including characters claimed later) or to **one
//! character**, for a secret. A player sees what was shown to the party, and
//! what was shown to a character they hold. Withdrawing a reveal deletes it.
//!
//! This module only answers "was it shown"; whether that is enough to see
//! the thing is decided by `npc_visibility` and `lore_visibility`, which also
//! weigh their own rules (an NPC's `visible_to_players`, an entry not being
//! hidden at all).

use std::collections::HashSet;

use diesel::prelude::*;
use uuid::Uuid;

use crate::schema::world_reveals;

/// The kinds of thing a Game Master may show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevealTarget {
    Actor,
    LoreEntry,
}

impl RevealTarget {
    pub fn as_db_str(self) -> &'static str {
        match self {
            RevealTarget::Actor => "actor",
            RevealTarget::LoreEntry => "lore_entry",
        }
    }
}

/// Every target of this kind in `world_id` shown to the party or to one of
/// the characters in `held`.
pub fn revealed_in_world(
    conn: &mut PgConnection,
    world_id: Uuid,
    target: RevealTarget,
    held: &HashSet<Uuid>,
) -> QueryResult<HashSet<Uuid>> {
    let held: Vec<Uuid> = held.iter().copied().collect();
    let rows = world_reveals::table
        .filter(world_reveals::world_id.eq(world_id))
        .filter(world_reveals::target_kind.eq(target.as_db_str()))
        .filter(
            world_reveals::to_actor_id
                .is_null()
                .or(world_reveals::to_actor_id.eq_any(held)),
        )
        .select((
            world_reveals::target_actor_id,
            world_reveals::target_lore_entry_id,
        ))
        .load::<(Option<Uuid>, Option<Uuid>)>(conn)?;
    Ok(rows
        .into_iter()
        .filter_map(|(actor, lore)| match target {
            RevealTarget::Actor => actor,
            RevealTarget::LoreEntry => lore,
        })
        .collect())
}

/// Whether this one target was shown to the party or to a character in `held`.
pub fn is_revealed(
    conn: &mut PgConnection,
    target: RevealTarget,
    target_id: Uuid,
    held: &HashSet<Uuid>,
) -> QueryResult<bool> {
    let held: Vec<Uuid> = held.iter().copied().collect();
    let to_whom = world_reveals::to_actor_id
        .is_null()
        .or(world_reveals::to_actor_id.eq_any(held));
    match target {
        RevealTarget::Actor => diesel::select(diesel::dsl::exists(
            world_reveals::table
                .filter(world_reveals::target_actor_id.eq(target_id))
                .filter(to_whom),
        ))
        .get_result(conn),
        RevealTarget::LoreEntry => diesel::select(diesel::dsl::exists(
            world_reveals::table
                .filter(world_reveals::target_lore_entry_id.eq(target_id))
                .filter(to_whom),
        ))
        .get_result(conn),
    }
}
