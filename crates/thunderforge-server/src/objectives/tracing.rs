//! Where things came from (spec 106 US6, R9). Every arrival in an inventory
//! from here on records a movement: a reward, an item added by hand, an
//! item picked up; and a revocation records what it took back. A row with
//! no movement arrived before tracing began, and says so.

use diesel::prelude::*;
use uuid::Uuid;

use crate::objectives::models::Movement;
use crate::schema::{world_actors, world_inventory_movements, world_items};

/// Why something moved, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Reward,
    Added,
    PickedUp,
    Revoked,
}

impl Reason {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Reason::Reward => "reward",
            Reason::Added => "added",
            Reason::PickedUp => "picked_up",
            Reason::Revoked => "revoked",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "reward" => Reason::Reward,
            "added" => Reason::Added,
            "picked_up" => Reason::PickedUp,
            "revoked" => Reason::Revoked,
            _ => return None,
        })
    }
}

/// Records one movement of `quantity` (negative when taken) of `item_id`
/// for `actor_id`. The world is the actor's.
pub fn record(
    conn: &mut PgConnection,
    actor_id: Uuid,
    item_id: Uuid,
    quantity: i32,
    reason: Reason,
    grant_id: Option<Uuid>,
    by: Uuid,
) -> QueryResult<()> {
    let world_id: Uuid = world_actors::table
        .find(actor_id)
        .select(world_actors::world_id)
        .first(conn)?;
    let name: String = world_items::table
        .find(item_id)
        .select(world_items::name)
        .first(conn)
        .optional()?
        .unwrap_or_default();
    diesel::insert_into(world_inventory_movements::table)
        .values((
            world_inventory_movements::world_id.eq(world_id),
            world_inventory_movements::actor_id.eq(actor_id),
            world_inventory_movements::item_id.eq(Some(item_id)),
            world_inventory_movements::item_name.eq(name),
            world_inventory_movements::quantity.eq(quantity),
            world_inventory_movements::reason.eq(reason.as_db_str()),
            world_inventory_movements::grant_id.eq(grant_id),
            world_inventory_movements::created_by.eq(by),
        ))
        .execute(conn)
        .map(|_| ())
}

/// Everything that moved in or out of `actor_id`'s inventory, newest first.
pub fn origins(conn: &mut PgConnection, actor_id: Uuid) -> QueryResult<Vec<Movement>> {
    world_inventory_movements::table
        .filter(world_inventory_movements::actor_id.eq(actor_id))
        .order(world_inventory_movements::created_at.desc())
        .select(Movement::as_select())
        .load(conn)
}

/// Every arrival of `item_id` anywhere, newest first.
pub fn receipts_of_item(conn: &mut PgConnection, item_id: Uuid) -> QueryResult<Vec<Movement>> {
    world_inventory_movements::table
        .filter(world_inventory_movements::item_id.eq(item_id))
        .filter(world_inventory_movements::quantity.gt(0))
        .order(world_inventory_movements::created_at.desc())
        .select(Movement::as_select())
        .load(conn)
}

#[cfg(test)]
#[path = "tracing_tests.rs"]
mod tracing_tests;
