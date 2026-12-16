//! Granting and revoking rewards (spec 106 R7, R8; Q3 A).
//!
//! A grant is one transaction that checks, applies and records: the items
//! go into the inventories, the amounts onto the sheets, and the grant, its
//! receipts, the log step and the world events are written with them. A
//! failure anywhere rolls all of it back and the Game Master is told why.
//! A boon or written reward is recorded against each recipient and applied
//! to nothing (FR-022).
//!
//! Revoking takes back what is still there, never below zero, and records
//! per recipient what it could not take back (FR-024): an item given away
//! since, gold already spent.

use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

use crate::combat::hit_points::{slot_column, write_slot_column};
use crate::combat::manifest::slot_key;
use crate::objectives::log::{self, Action, Step};
use crate::objectives::manifest::SystemRewards;
use crate::objectives::models::{Grant, PlannedReward, Receipt};
use crate::objectives::rewards::{self, Kind};
use crate::objectives::store::{Outcome, Refusal};
use crate::objectives::tracing::Reason;
use crate::schema::{
    world_actor_inventory, world_actor_system_data, world_actors, world_objective_rewards,
    world_objective_tasks, world_objectives, world_reward_grants, world_reward_receipts,
};
use crate::world_events::{EVENT_CODE_ACTOR_SHEET_CHANGED, record_world_event};

/// Spec 109: the sqlx path, beside the Diesel one until that goes (T035).
#[path = "grant_pg.rs"]
mod pg;
pub use pg::*;

/// How an amount reaches several characters (FR-020).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    Each,
    Shared,
}

impl Share {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Share::Each => "each",
            Share::Shared => "shared",
        }
    }
}

/// What the Game Master asks to grant.
#[derive(Debug, Clone)]
pub struct GrantDraft {
    pub world_id: Uuid,
    pub planned_reward_id: Option<Uuid>,
    pub objective_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub kind: Option<Kind>,
    pub item_id: Option<Uuid>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub actor_ids: Vec<Uuid>,
    pub share: Share,
}

/// The split of `amount` among `n` recipients, in the order listed: each
/// gets the amount, or shared, the amount divided with the remainder one
/// each to the first (R7).
pub fn split(amount: i32, n: usize, share: Share) -> Vec<i32> {
    if n == 0 {
        return Vec::new();
    }
    match share {
        Share::Each => vec![amount; n],
        Share::Shared => {
            let base = amount / n as i32;
            let rest = (amount % n as i32) as usize;
            (0..n).map(|i| base + i32::from(i < rest)).collect()
        }
    }
}

/// The number at a dotted `path` in a sheet blob; absent reads as zero.
fn number_at(value: &serde_json::Value, path: &str) -> i64 {
    path.split('.')
        .try_fold(value, |node, part| node.get(part))
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(0)
}

/// `value` with `n` at `path`, making the objects on the way.
fn with_number(mut value: serde_json::Value, path: &str, n: i64) -> serde_json::Value {
    if !value.is_object() {
        value = serde_json::json!({});
    }
    let parts: Vec<&str> = path.split('.').collect();
    let mut node = &mut value;
    for part in &parts[..parts.len() - 1] {
        let map = node.as_object_mut().expect("an object");
        let next = map
            .entry(part.to_string())
            .or_insert_with(|| serde_json::json!({}));
        if !next.is_object() {
            *next = serde_json::json!({});
        }
        node = next;
    }
    node.as_object_mut()
        .expect("an object")
        .insert(parts[parts.len() - 1].to_string(), serde_json::json!(n));
    value
}

/// Adds `delta` (negative to take back) to the declared number on
/// `actor_id`'s sheet, never below zero. Returns how much actually moved.
fn add_to_sheet(
    conn: &mut PgConnection,
    world_id: Uuid,
    units: &SystemRewards,
    unit: &str,
    actor_id: Uuid,
    label: &str,
    delta: i64,
    by: Uuid,
) -> Outcome<i64> {
    let (_, declared) = units
        .unit(unit)
        .ok_or_else(|| format!("This world's game system no longer declares `{unit}`"))?;
    let key = slot_key(&declared.slot);
    let lock = |conn: &mut PgConnection| {
        world_actor_system_data::table
            .filter(world_actor_system_data::actor_id.eq(actor_id))
            .select(crate::models::ActorSystemData::as_select())
            .for_update()
            .first::<crate::models::ActorSystemData>(conn)
            .optional()
    };
    let row = match lock(conn)? {
        Some(row) => row,
        // A character nobody has filled in yet: its sheet starts here. On
        // a take-back there is nothing to take, and nothing is made.
        None if delta < 0 => return Ok(0),
        None => {
            let system = crate::world_system_settings::system_of_world(conn, world_id)?
                .ok_or_else(|| {
                    format!("{label} has no game system to keep {} in", declared.label)
                })?;
            diesel::insert_into(world_actor_system_data::table)
                .values(&crate::models::NewActorSystemData {
                    actor_id,
                    game_system_id: system,
                    ability_data: None,
                    resource_data: None,
                    proficiency_data: None,
                    trait_data: None,
                    spell_data: None,
                    created_by: by,
                    updated_by: by,
                })
                .on_conflict_do_nothing()
                .execute(conn)?;
            lock(conn)?.ok_or_else(|| format!("{label} has no character sheet"))?
        }
    };
    let slot = slot_column(&row, &key).unwrap_or_else(|| serde_json::json!({}));
    let before = number_at(&slot, &declared.path);
    let after = (before + delta).max(0);
    if after == before {
        return Ok(0);
    }
    let written = with_number(slot, &declared.path, after);
    crate::systems::validate_actor_system_data(&row.game_system_id, &key, &written)
        .map_err(|e| format!("{label}'s sheet refused it: {e}"))?;
    write_slot_column(conn, row.id, &key, &written, by)?;
    record_world_event(
        conn,
        world_id,
        EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({ "action": "changed", "actorId": actor_id, "dataType": key })),
        by,
    )
    .map_err(|e| Refusal(e.message))?;
    Ok(after - before)
}

/// One line for the log: "30 Gold pieces, shared", "Ring of Warmth".
pub fn describe(grant: &Grant) -> String {
    let amount = grant.amount.unwrap_or(0);
    let what = match Kind::from_db(&grant.kind) {
        Some(Kind::Item) => {
            let name = grant.item_name.clone().unwrap_or_default();
            if amount > 1 {
                format!("{amount} × {name}")
            } else {
                name
            }
        }
        Some(Kind::Currency) | Some(Kind::Advancement) => format!(
            "{amount} {}",
            grant
                .unit_label
                .clone()
                .or(grant.unit.clone())
                .unwrap_or_default()
        ),
        Some(Kind::Boon) => grant.title.clone().unwrap_or_default(),
        _ => grant.body.clone().unwrap_or_default(),
    };
    if grant.share == "shared" {
        format!("{what}, shared")
    } else {
        what
    }
}

/// The recipients' labels, in order, each a character of `world_id`.
fn recipients(conn: &mut PgConnection, world_id: Uuid, ids: &[Uuid]) -> Outcome<Vec<String>> {
    if ids.is_empty() {
        return Err("Choose who receives it".into());
    }
    let mut labels = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        if ids[..i].contains(id) {
            return Err("A character is listed twice".into());
        }
        let label = world_actors::table
            .filter(world_actors::id.eq(id))
            .filter(world_actors::world_id.eq(world_id))
            .select(world_actors::label)
            .first::<String>(conn)
            .optional()?
            .ok_or("Grant rewards to characters of this world")?;
        labels.push(label);
    }
    Ok(labels)
}

/// Who a standing grant of a planned reward went to, for the refusal.
fn already_granted(conn: &mut PgConnection, planned: Uuid) -> QueryResult<Option<Vec<String>>> {
    let grant = world_reward_grants::table
        .filter(world_reward_grants::planned_reward_id.eq(planned))
        .filter(world_reward_grants::revoked_at.is_null())
        .select(world_reward_grants::id)
        .first::<Uuid>(conn)
        .optional()?;
    let Some(grant) = grant else { return Ok(None) };
    Ok(Some(
        world_reward_receipts::table
            .filter(world_reward_receipts::grant_id.eq(grant))
            .order(world_reward_receipts::position)
            .select(world_reward_receipts::actor_label)
            .load(conn)?,
    ))
}

/// A grant and what it changed.
#[derive(Debug, Clone)]
pub struct Granted {
    pub grant: Grant,
    pub receipts: Vec<Receipt>,
}

pub fn load(conn: &mut PgConnection, grant_id: Uuid) -> QueryResult<Granted> {
    let grant = world_reward_grants::table
        .find(grant_id)
        .select(Grant::as_select())
        .first(conn)?;
    let receipts = world_reward_receipts::table
        .filter(world_reward_receipts::grant_id.eq(grant_id))
        .order(world_reward_receipts::position)
        .select(Receipt::as_select())
        .load(conn)?;
    Ok(Granted { grant, receipts })
}

/// R7: grant, apply and record, all or nothing. The caller has checked the
/// granter runs the world and play is not paused.
pub fn grant(
    conn: &mut PgConnection,
    units: &SystemRewards,
    by: Uuid,
    draft: GrantDraft,
) -> Outcome<Granted> {
    conn.transaction(|conn| {
        let world_id = draft.world_id;
        // A planned reward brings its own description, objective and step.
        let planned: Option<PlannedReward> = match draft.planned_reward_id {
            Some(id) => Some(
                world_objective_rewards::table
                    .find(id)
                    .filter(world_objective_rewards::world_id.eq(world_id))
                    .select(PlannedReward::as_select())
                    .for_update()
                    .first(conn)
                    .optional()?
                    .ok_or("Reward not found")?,
            ),
            None => None,
        };
        if let Some(p) = &planned
            && let Some(names) = already_granted(conn, p.id)?
        {
            return Err(format!("This reward was already granted, to {}", names.join(", ")).into());
        }
        let (objective_id, task_id, kind, item_id, amount, unit, title, body) = match &planned {
            Some(p) => (
                Some(p.objective_id),
                p.task_id,
                Kind::from_db(&p.kind).ok_or("Unknown reward")?,
                p.item_id,
                p.amount,
                p.unit.clone(),
                p.title.clone(),
                p.body.clone(),
            ),
            None => (
                draft.objective_id,
                draft.task_id,
                draft.kind.ok_or("Choose what kind of reward it is")?,
                draft.item_id,
                draft.amount,
                draft.unit.clone(),
                draft.title.clone(),
                draft.body.clone(),
            ),
        };
        let objective_id = objective_id.ok_or("A reward is granted for an objective")?;
        let objective_title = world_objectives::table
            .find(objective_id)
            .filter(world_objectives::world_id.eq(world_id))
            .select(world_objectives::title)
            .first::<String>(conn)
            .optional()?
            .ok_or("Objective not found")?;
        let task_title = match task_id {
            Some(t) => Some(
                world_objective_tasks::table
                    .find(t)
                    .filter(world_objective_tasks::objective_id.eq(objective_id))
                    .select(world_objective_tasks::title)
                    .first::<String>(conn)
                    .optional()?
                    .ok_or("That step is not part of this objective")?,
            ),
            None => None,
        };
        let checked = rewards::check(
            conn,
            world_id,
            units,
            kind,
            item_id,
            amount,
            unit.as_deref(),
            &title,
            &body,
        )?;
        let labels = recipients(conn, world_id, &draft.actor_ids)?;
        let share = if kind.counted() {
            draft.share
        } else {
            Share::Each
        };
        let shares = match checked.amount {
            Some(total) => split(total, draft.actor_ids.len(), share),
            None => vec![0; draft.actor_ids.len()],
        };

        let grant_id = Uuid::now_v7();
        diesel::insert_into(world_reward_grants::table)
            .values((
                world_reward_grants::id.eq(grant_id),
                world_reward_grants::world_id.eq(world_id),
                world_reward_grants::objective_id.eq(Some(objective_id)),
                world_reward_grants::task_id.eq(task_id),
                world_reward_grants::planned_reward_id.eq(planned.as_ref().map(|p| p.id)),
                world_reward_grants::objective_title.eq(Some(&objective_title)),
                world_reward_grants::kind.eq(kind.as_db_str()),
                world_reward_grants::item_id.eq(item_id.filter(|_| kind == Kind::Item)),
                world_reward_grants::item_name.eq(&checked.item_name),
                world_reward_grants::amount.eq(checked.amount),
                world_reward_grants::unit.eq(&checked.unit),
                world_reward_grants::unit_label.eq(&checked.unit_label),
                world_reward_grants::title.eq(&checked.title),
                world_reward_grants::body.eq(&checked.body),
                world_reward_grants::share.eq(share.as_db_str()),
                world_reward_grants::granted_by.eq(by),
            ))
            .execute(conn)?;

        for (position, ((actor_id, label), each)) in draft
            .actor_ids
            .iter()
            .zip(labels.iter())
            .zip(shares.iter())
            .enumerate()
        {
            if *each > 0 {
                match kind {
                    Kind::Item => {
                        let item = item_id.expect("checked");
                        crate::graphql::mutations_inventory::upsert_inventory_entry(
                            conn,
                            *actor_id,
                            item,
                            *each,
                            by,
                            Reason::Reward,
                            Some(grant_id),
                        )?;
                    }
                    Kind::Currency | Kind::Advancement => {
                        let unit = checked.unit.as_deref().expect("checked");
                        add_to_sheet(
                            conn,
                            world_id,
                            units,
                            unit,
                            *actor_id,
                            label,
                            i64::from(*each),
                            by,
                        )?;
                    }
                    Kind::Boon | Kind::Text => {}
                }
            }
            diesel::insert_into(world_reward_receipts::table)
                .values((
                    world_reward_receipts::grant_id.eq(grant_id),
                    world_reward_receipts::actor_id.eq(actor_id),
                    world_reward_receipts::actor_label.eq(label),
                    world_reward_receipts::amount.eq(each),
                    world_reward_receipts::position.eq(position as i32),
                ))
                .execute(conn)?;
        }

        let granted = load(conn, grant_id)?;
        log::record(
            conn,
            Step {
                world_id,
                by,
                action: Action::Granted,
                objective_id: Some(objective_id),
                task_id,
                objective_title,
                task_title,
                detail: Some(describe(&granted.grant)),
                actor_ids: draft.actor_ids.clone(),
                to_party: false,
                grant_id: Some(grant_id),
            },
        )?;
        Ok(granted)
    })
}

/// R8: take back what is still there. A grant revoked twice is refused.
pub fn revoke(
    conn: &mut PgConnection,
    units: &SystemRewards,
    by: Uuid,
    grant_id: Uuid,
) -> Outcome<Granted> {
    conn.transaction(|conn| {
        let Granted { grant, receipts } =
            load(conn, grant_id).optional()?.ok_or("Grant not found")?;
        if grant.revoked_at.is_some() {
            return Err("This grant was already taken back".into());
        }
        let kind = Kind::from_db(&grant.kind).ok_or("Unknown reward")?;
        let mut short: Vec<String> = Vec::new();
        for receipt in &receipts {
            let (taken, shortfall) = match kind {
                Kind::Item => {
                    let held = match grant.item_id {
                        Some(item) => world_actor_inventory::table
                            .filter(world_actor_inventory::actor_id.eq(receipt.actor_id))
                            .filter(world_actor_inventory::item_id.eq(item))
                            .select((world_actor_inventory::id, world_actor_inventory::quantity))
                            .for_update()
                            .first::<(Uuid, i32)>(conn)
                            .optional()?,
                        None => None,
                    };
                    let (row, have) = held.unwrap_or((Uuid::nil(), 0));
                    let take = receipt.amount.min(have).max(0);
                    if take > 0 {
                        if have - take == 0 {
                            diesel::delete(world_actor_inventory::table.find(row)).execute(conn)?;
                        } else {
                            diesel::update(world_actor_inventory::table.find(row))
                                .set((
                                    world_actor_inventory::quantity.eq(have - take),
                                    world_actor_inventory::updated_at.eq(Utc::now().naive_utc()),
                                    world_actor_inventory::updated_by.eq(Some(by)),
                                ))
                                .execute(conn)?;
                        }
                        crate::objectives::tracing::record(
                            conn,
                            receipt.actor_id,
                            grant.item_id.expect("an item was held"),
                            -take,
                            Reason::Revoked,
                            Some(grant_id),
                            by,
                        )?;
                    }
                    (take, receipt.amount - take)
                }
                Kind::Currency | Kind::Advancement => {
                    let unit = grant.unit.clone().unwrap_or_default();
                    let moved = if receipt.amount > 0 {
                        add_to_sheet(
                            conn,
                            grant.world_id,
                            units,
                            &unit,
                            receipt.actor_id,
                            &receipt.actor_label,
                            -i64::from(receipt.amount),
                            by,
                        )?
                    } else {
                        0
                    };
                    let take = (-moved) as i32;
                    (take, receipt.amount - take)
                }
                Kind::Boon | Kind::Text => (0, 0),
            };
            if shortfall > 0 {
                short.push(format!(
                    "{} of {} from {}",
                    shortfall, receipt.amount, receipt.actor_label
                ));
            }
            diesel::update(world_reward_receipts::table.find(receipt.id))
                .set((
                    world_reward_receipts::taken_back.eq(taken),
                    world_reward_receipts::shortfall.eq(shortfall),
                ))
                .execute(conn)?;
        }
        diesel::update(world_reward_grants::table.find(grant_id))
            .set((
                world_reward_grants::revoked_by.eq(Some(by)),
                world_reward_grants::revoked_at.eq(Some(Utc::now())),
            ))
            .execute(conn)?;
        let detail = if short.is_empty() {
            describe(&grant)
        } else {
            format!(
                "{}; could not take back {}",
                describe(&grant),
                short.join(", ")
            )
        };
        let (objective_title, task_title) = match grant.objective_id {
            Some(o) => log::titles(conn, o, grant.task_id)?,
            None => (grant.objective_title.clone().unwrap_or_default(), None),
        };
        log::record(
            conn,
            Step {
                world_id: grant.world_id,
                by,
                action: Action::Revoked,
                objective_id: grant.objective_id,
                task_id: grant.task_id,
                objective_title,
                task_title,
                detail: Some(detail),
                actor_ids: receipts.iter().map(|r| r.actor_id).collect(),
                to_party: false,
                grant_id: Some(grant_id),
            },
        )?;
        Ok(load(conn, grant_id)?)
    })
}

#[cfg(test)]
#[path = "grant_tests.rs"]
mod grant_tests;
