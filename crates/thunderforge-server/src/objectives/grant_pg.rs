//! Spec 109: granting and revoking through sqlx, beside the Diesel path in
//! the parent module until that goes (T035). The same checks, statements,
//! order, locks and sentences, in one transaction each.

use chrono::Utc;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::{GrantDraft, Granted, Share, describe, number_at, split, with_number};
use crate::combat::hit_points::{slot_column, write_slot_column_pg};
use crate::combat::manifest::slot_key;
use crate::objectives::log::{self, Action, Step};
use crate::objectives::manifest::SystemRewards;
use crate::objectives::models::{Grant, PlannedReward, Receipt};
use crate::objectives::rewards::{self, Kind};
use crate::objectives::store::{Outcome, Refusal};
use crate::objectives::tracing::Reason;
use crate::world_events::{EVENT_CODE_ACTOR_SHEET_CHANGED, record_world_event_pg};

/// A private twin of `graphql::mutations_inventory::upsert_inventory_entry`
/// (area B2, still Diesel): the row topped up or made, and where it came
/// from, in a savepoint of the caller's transaction as Diesel's nested
/// transaction was. The same sentences.
/// TODO(109): switch to area B2's twin when it lands (T031).
async fn upsert_inventory_entry_pg(
    conn: &mut PgConnection,
    actor_id: Uuid,
    item_id: Uuid,
    quantity: i32,
    acting_user_id: Uuid,
    reason: Reason,
    grant_id: Option<Uuid>,
) -> Result<(), String> {
    let traced = |e: sqlx::Error| format!("Failed to record where the item came from: {e}");
    let mut tx = conn.begin().await.map_err(traced)?;
    let item_name = sqlx::query_scalar!("SELECT name FROM world_items WHERE id = $1", item_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| "Item not found".to_string())?;
    sqlx::query!(
        "INSERT INTO world_actor_inventory
             (actor_id, item_id, item_name_snapshot, quantity, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (actor_id, item_id) DO UPDATE SET
             quantity = world_actor_inventory.quantity + $4,
             item_name_snapshot = EXCLUDED.item_name_snapshot,
             updated_at = $6,
             updated_by = EXCLUDED.updated_by",
        actor_id,
        item_id,
        item_name,
        quantity,
        acting_user_id,
        Utc::now().naive_utc(),
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("Failed to add item to inventory: {e}"))?;
    crate::objectives::tracing::record_pg(
        &mut tx,
        actor_id,
        item_id,
        quantity,
        reason,
        grant_id,
        acting_user_id,
    )
    .await
    .map_err(traced)?;
    tx.commit().await.map_err(traced)?;
    Ok(())
}

async fn lock_sheet_pg(
    conn: &mut PgConnection,
    actor_id: Uuid,
) -> Result<Option<crate::models::ActorSystemData>, sqlx::Error> {
    sqlx::query_as!(
        crate::models::ActorSystemData,
        "SELECT id, actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                trait_data, spell_data, created_by, updated_by, created_at, updated_at
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1 FOR UPDATE",
        actor_id
    )
    .fetch_optional(conn)
    .await
}

/// `add_to_sheet` through sqlx.
#[allow(clippy::too_many_arguments)]
async fn add_to_sheet_pg(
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
    let row = match lock_sheet_pg(&mut *conn, actor_id).await? {
        Some(row) => row,
        None if delta < 0 => return Ok(0),
        None => {
            let system = crate::world_system_settings::system_of_world_pg(&mut *conn, world_id)
                .await?
                .ok_or_else(|| {
                    format!("{label} has no game system to keep {} in", declared.label)
                })?;
            sqlx::query!(
                "INSERT INTO world_actor_system_data
                     (actor_id, game_system_id, created_by, updated_by)
                 VALUES ($1, $2, $3, $3)
                 ON CONFLICT DO NOTHING",
                actor_id,
                system,
                by,
            )
            .execute(&mut *conn)
            .await?;
            lock_sheet_pg(&mut *conn, actor_id)
                .await?
                .ok_or_else(|| format!("{label} has no character sheet"))?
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
    write_slot_column_pg(&mut *conn, row.id, &key, &written, by).await?;
    record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({ "action": "changed", "actorId": actor_id, "dataType": key })),
        by,
    )
    .await
    .map_err(|e| Refusal(e.message))?;
    Ok(after - before)
}

/// `recipients` through sqlx.
async fn recipients_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    ids: &[Uuid],
) -> Outcome<Vec<String>> {
    if ids.is_empty() {
        return Err("Choose who receives it".into());
    }
    let mut labels = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        if ids[..i].contains(id) {
            return Err("A character is listed twice".into());
        }
        let label = sqlx::query_scalar!(
            "SELECT label FROM world_actors WHERE id = $1 AND world_id = $2",
            id,
            world_id,
        )
        .fetch_optional(&mut *conn)
        .await?
        .ok_or("Grant rewards to characters of this world")?;
        labels.push(label);
    }
    Ok(labels)
}

/// `already_granted` through sqlx.
async fn already_granted_pg(
    conn: &mut PgConnection,
    planned: Uuid,
) -> Result<Option<Vec<String>>, sqlx::Error> {
    let grant = sqlx::query_scalar!(
        "SELECT id FROM world_reward_grants
         WHERE planned_reward_id = $1 AND revoked_at IS NULL LIMIT 1",
        planned
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(grant) = grant else { return Ok(None) };
    Ok(Some(
        sqlx::query_scalar!(
            "SELECT actor_label FROM world_reward_receipts WHERE grant_id = $1 ORDER BY position",
            grant
        )
        .fetch_all(&mut *conn)
        .await?,
    ))
}

/// [`super::load`] through sqlx.
pub async fn load_pg(conn: &mut PgConnection, grant_id: Uuid) -> Result<Granted, sqlx::Error> {
    let grant = sqlx::query_as!(
        Grant,
        "SELECT id, world_id, objective_id, task_id, planned_reward_id, objective_title, kind,
                item_id, item_name, amount, unit, unit_label, title, body, share, granted_by,
                granted_at, revoked_by, revoked_at
         FROM world_reward_grants WHERE id = $1",
        grant_id
    )
    .fetch_one(&mut *conn)
    .await?;
    let receipts = sqlx::query_as!(
        Receipt,
        "SELECT id, grant_id, actor_id, actor_label, amount, taken_back, shortfall, position
         FROM world_reward_receipts WHERE grant_id = $1 ORDER BY position",
        grant_id
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(Granted { grant, receipts })
}

/// [`super::grant`] through sqlx: grant, apply and record, all or nothing.
pub async fn grant_pg(
    conn: &mut PgConnection,
    units: &SystemRewards,
    by: Uuid,
    draft: GrantDraft,
) -> Outcome<Granted> {
    let mut tx = conn.begin().await?;
    let world_id = draft.world_id;
    let planned: Option<PlannedReward> = match draft.planned_reward_id {
        Some(id) => Some(
            sqlx::query_as!(
                PlannedReward,
                "SELECT id, world_id, objective_id, task_id, kind, item_id, item_name, amount,
                        unit, title, body, known, position, created_by, updated_by, created_at,
                        updated_at
                 FROM world_objective_rewards WHERE id = $1 AND world_id = $2 FOR UPDATE",
                id,
                world_id,
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or("Reward not found")?,
        ),
        None => None,
    };
    if let Some(p) = &planned
        && let Some(names) = already_granted_pg(&mut tx, p.id).await?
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
    let objective_title = sqlx::query_scalar!(
        "SELECT title FROM world_objectives WHERE id = $1 AND world_id = $2",
        objective_id,
        world_id,
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or("Objective not found")?;
    let task_title = match task_id {
        Some(t) => Some(
            sqlx::query_scalar!(
                "SELECT title FROM world_objective_tasks WHERE id = $1 AND objective_id = $2",
                t,
                objective_id,
            )
            .fetch_optional(&mut *tx)
            .await?
            .ok_or("That step is not part of this objective")?,
        ),
        None => None,
    };
    let checked = rewards::check_pg(
        &mut tx,
        world_id,
        units,
        kind,
        item_id,
        amount,
        unit.as_deref(),
        &title,
        &body,
    )
    .await?;
    let labels = recipients_pg(&mut tx, world_id, &draft.actor_ids).await?;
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
    sqlx::query!(
        "INSERT INTO world_reward_grants (id, world_id, objective_id, task_id,
             planned_reward_id, objective_title, kind, item_id, item_name, amount, unit,
             unit_label, title, body, share, granted_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
        grant_id,
        world_id,
        objective_id,
        task_id,
        planned.as_ref().map(|p| p.id),
        objective_title,
        kind.as_db_str(),
        item_id.filter(|_| kind == Kind::Item),
        checked.item_name,
        checked.amount,
        checked.unit,
        checked.unit_label,
        checked.title,
        checked.body,
        share.as_db_str(),
        by,
    )
    .execute(&mut *tx)
    .await?;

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
                    upsert_inventory_entry_pg(
                        &mut tx,
                        *actor_id,
                        item,
                        *each,
                        by,
                        Reason::Reward,
                        Some(grant_id),
                    )
                    .await?;
                }
                Kind::Currency | Kind::Advancement => {
                    let unit = checked.unit.as_deref().expect("checked");
                    add_to_sheet_pg(
                        &mut tx,
                        world_id,
                        units,
                        unit,
                        *actor_id,
                        label,
                        i64::from(*each),
                        by,
                    )
                    .await?;
                }
                Kind::Boon | Kind::Text => {}
            }
        }
        sqlx::query!(
            "INSERT INTO world_reward_receipts (grant_id, actor_id, actor_label, amount, position)
             VALUES ($1, $2, $3, $4, $5)",
            grant_id,
            actor_id,
            label,
            each,
            position as i32,
        )
        .execute(&mut *tx)
        .await?;
    }

    let granted = load_pg(&mut tx, grant_id).await?;
    log::record_pg(
        &mut tx,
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
    )
    .await?;
    tx.commit().await?;
    Ok(granted)
}

/// [`super::revoke`] through sqlx: take back what is still there.
pub async fn revoke_pg(
    conn: &mut PgConnection,
    units: &SystemRewards,
    by: Uuid,
    grant_id: Uuid,
) -> Outcome<Granted> {
    let mut tx = conn.begin().await?;
    let Granted { grant, receipts } = match load_pg(&mut tx, grant_id).await {
        Ok(granted) => granted,
        Err(sqlx::Error::RowNotFound) => return Err("Grant not found".into()),
        Err(e) => return Err(e.into()),
    };
    if grant.revoked_at.is_some() {
        return Err("This grant was already taken back".into());
    }
    let kind = Kind::from_db(&grant.kind).ok_or("Unknown reward")?;
    let mut short: Vec<String> = Vec::new();
    for receipt in &receipts {
        let (taken, shortfall) = match kind {
            Kind::Item => {
                let held = match grant.item_id {
                    Some(item) => sqlx::query!(
                        "SELECT id, quantity FROM world_actor_inventory
                         WHERE actor_id = $1 AND item_id = $2 LIMIT 1 FOR UPDATE",
                        receipt.actor_id,
                        item,
                    )
                    .fetch_optional(&mut *tx)
                    .await?
                    .map(|r| (r.id, r.quantity)),
                    None => None,
                };
                let (row, have) = held.unwrap_or((Uuid::nil(), 0));
                let take = receipt.amount.min(have).max(0);
                if take > 0 {
                    if have - take == 0 {
                        sqlx::query!("DELETE FROM world_actor_inventory WHERE id = $1", row)
                            .execute(&mut *tx)
                            .await?;
                    } else {
                        sqlx::query!(
                            "UPDATE world_actor_inventory
                             SET quantity = $2, updated_at = $3, updated_by = $4 WHERE id = $1",
                            row,
                            have - take,
                            Utc::now().naive_utc(),
                            by,
                        )
                        .execute(&mut *tx)
                        .await?;
                    }
                    crate::objectives::tracing::record_pg(
                        &mut tx,
                        receipt.actor_id,
                        grant.item_id.expect("an item was held"),
                        -take,
                        Reason::Revoked,
                        Some(grant_id),
                        by,
                    )
                    .await?;
                }
                (take, receipt.amount - take)
            }
            Kind::Currency | Kind::Advancement => {
                let unit = grant.unit.clone().unwrap_or_default();
                let moved = if receipt.amount > 0 {
                    add_to_sheet_pg(
                        &mut tx,
                        grant.world_id,
                        units,
                        &unit,
                        receipt.actor_id,
                        &receipt.actor_label,
                        -i64::from(receipt.amount),
                        by,
                    )
                    .await?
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
        sqlx::query!(
            "UPDATE world_reward_receipts SET taken_back = $2, shortfall = $3 WHERE id = $1",
            receipt.id,
            taken,
            shortfall,
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query!(
        "UPDATE world_reward_grants SET revoked_by = $2, revoked_at = $3 WHERE id = $1",
        grant_id,
        by,
        Utc::now(),
    )
    .execute(&mut *tx)
    .await?;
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
        Some(o) => log::titles_pg(&mut tx, o, grant.task_id).await?,
        None => (grant.objective_title.clone().unwrap_or_default(), None),
    };
    log::record_pg(
        &mut tx,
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
    )
    .await?;
    let granted = load_pg(&mut tx, grant_id).await?;
    tx.commit().await?;
    Ok(granted)
}
