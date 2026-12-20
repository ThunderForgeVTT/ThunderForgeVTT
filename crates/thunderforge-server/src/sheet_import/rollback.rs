//! Rolling an actor back to before an import (contracts/graphql-sheet-import.md,
//! `rollBackActor`).
//!
//! The target import's before-snapshot is the actor as it was. The sheet's
//! fields and links return to it; the play-state values the system declares
//! keep what the table has now (FR-044a). Only the world's GM may do this
//! (FR-044b), and the rollback is itself a record, so it can be undone too.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

use super::error::SheetImportError;
use super::snapshot::{self, AbilityLink, ActorState, DATA_TYPES, InventoryLink};
use super::{ActorImport, ActorImportKind};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::staged_content::StagedState;
use crate::state::AppState;

/// The play-state entry that keeps an ability's spent uses.
const LINK_USES: &str = "links.uses_used";

fn db(error: impl std::fmt::Display) -> SheetImportError {
    SheetImportError::Database(error.to_string())
}

pub async fn roll_back_actor_impl(
    state: &AppState,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    to_import_id: Uuid,
) -> Result<ActorImport, SheetImportError> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    roll_back(
        &mut conn,
        systems_dir,
        user_id,
        is_admin,
        actor_id,
        to_import_id,
    )
    .await
}

async fn roll_back(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    to_import_id: Uuid,
) -> Result<ActorImport, SheetImportError> {
    use sqlx::Connection as _;

    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?
    .ok_or_else(|| SheetImportError::Forbidden("You are not at this table.".into()))?;
    if !crate::world::twins::actor_in_world(conn, user_id, is_admin, world_id)
        .await
        .runs_the_world()
    {
        return Err(SheetImportError::Forbidden(
            "Only the Game Master can roll a character back.".into(),
        ));
    }
    refuse_if_paused_pg(conn, world_id).await?;
    let target = sqlx::query_as!(
        ActorImport,
        r#"SELECT id, world_id, actor_id, version_id, kind AS "kind: ActorImportKind",
                  restored_from, before_snapshot, written, plan_hash, applied_at,
                  created_by, updated_by
           FROM actor_imports WHERE id = $1 LIMIT 1"#,
        to_import_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?
    .filter(|import| import.actor_id == actor_id)
    .ok_or_else(|| SheetImportError::Invalid("that import is not this character's".into()))?;
    let restored: ActorState = serde_json::from_value(target.before_snapshot.clone())
        .map_err(|e| SheetImportError::Invalid(format!("the snapshot does not read: {e}")))?;

    let ctx = snapshot::load(conn, actor_id).await.map_err(db)?;
    let play_state = super::preview::mapping_for(systems_dir, &ctx.actor)
        .map(|(_, mapping)| mapping.play_state)
        .unwrap_or_default();
    let play_state = kept_through_rollback(&play_state, &target.written);
    let system = ctx.actor.game_system_id.clone().unwrap_or_default();
    let before = serde_json::to_value(&ctx.state).map_err(db)?;

    let mut tx = conn.begin().await.map_err(db)?;
    sqlx::query!(
        "UPDATE world_actors SET label = $2, updated_at = $3 WHERE id = $1",
        actor_id,
        restored.label,
        Utc::now().naive_utc(),
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    if let Some(described) = &restored.description {
        sqlx::query!(
            "UPDATE world_actors SET description = $2 WHERE id = $1",
            actor_id,
            described.text,
        )
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    }
    let data = restore_data(&ctx.state, &restored, &play_state);
    write_data(&mut tx, user_id, actor_id, &system, &data).await?;
    let keep_uses = play_state.contains(LINK_USES);
    let abilities = restore_abilities(&mut tx, actor_id, &ctx.state, &restored, keep_uses).await?;
    let items = restore_inventory(&mut tx, user_id, actor_id, &ctx.state, &restored).await?;
    let written = json!({
        "dataTypes": data.keys().collect::<Vec<_>>(),
        "links": abilities.into_iter().chain(items).collect::<Vec<_>>(),
    });

    let record = sqlx::query_as!(
        ActorImport,
        r#"INSERT INTO actor_imports (world_id, actor_id, version_id, kind, restored_from,
               before_snapshot, written, plan_hash, created_by, updated_by)
           VALUES ($1, $2, NULL, $3, $4, $5, $6, NULL, $7, $7)
           RETURNING id, world_id, actor_id, version_id, kind AS "kind: ActorImportKind",
                     restored_from, before_snapshot, written, plan_hash, applied_at,
                     created_by, updated_by"#,
        world_id,
        actor_id,
        ActorImportKind::Rollback as ActorImportKind,
        to_import_id,
        before,
        written,
        user_id,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    crate::world_events::record_world_event_pg(
        &mut tx,
        world_id,
        crate::world_events::EVENT_CODE_ACTOR_ROLLED_BACK,
        Some(json!({ "actorId": actor_id, "importId": record.id })),
        user_id,
    )
    .await
    .map_err(|e| SheetImportError::Database(e.message))?;
    tx.commit().await.map_err(db)?;
    Ok(record)
}

/// The play-state targets a rollback carries over from now: all of them,
/// except the ones the rolled-back import itself overwrote (spec 120
/// FR-031). Those were the person's choice to replace, as when a new
/// character took the seat, so undoing the import brings the old values
/// back with it.
pub fn kept_through_rollback(play_state: &BTreeSet<String>, written: &Value) -> BTreeSet<String> {
    let overwritten: BTreeSet<&str> = written
        .get("playStateOverwritten")
        .and_then(Value::as_array)
        .map(|fields| fields.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    play_state
        .iter()
        .filter(|target| !overwritten.contains(target.as_str()))
        .cloned()
        .collect()
}

/// Each data type as the snapshot holds it, with the play-state values
/// carried over from now. A type the snapshot has no data for is cleared:
/// there is no sheet to keep play state in.
pub fn restore_data(
    current: &ActorState,
    restored: &ActorState,
    play_state: &BTreeSet<String>,
) -> BTreeMap<String, Option<Value>> {
    DATA_TYPES
        .iter()
        .map(|data_type| {
            let value = restored.system_data.get(*data_type).map(|then| {
                let mut then = then.clone();
                if let Some(now) = current.system_data.get(*data_type) {
                    for target in play_state {
                        if let Some(path) = target
                            .strip_prefix(*data_type)
                            .and_then(|rest| rest.strip_prefix('.'))
                        {
                            let segments: Vec<&str> = path.split('.').collect();
                            keep_play_state(&mut then, now, &segments);
                        }
                    }
                }
                then
            });
            (data_type.to_string(), value)
        })
        .collect()
}

/// Copy the value at `path` from `now` into `then`; absent now means absent
/// after. A segment ending `[]` walks the array element by element.
pub fn keep_play_state(then: &mut Value, now: &Value, path: &[&str]) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let Some(then) = then.as_object_mut() else {
        return;
    };
    let now = now.as_object();
    if let Some(key) = first.strip_suffix("[]") {
        let (Some(Value::Array(then)), Some(Value::Array(now))) =
            (then.get_mut(key), now.and_then(|n| n.get(key)))
        else {
            return;
        };
        for (then, now) in then.iter_mut().zip(now) {
            keep_play_state(then, now, rest);
        }
        return;
    }
    let now = now.and_then(|n| n.get(*first));
    if rest.is_empty() {
        match now {
            Some(value) => {
                then.insert(first.to_string(), value.clone());
            }
            None => {
                then.remove(*first);
            }
        }
    } else if let (Some(then), Some(now)) = (then.get_mut(*first), now) {
        keep_play_state(then, now, rest);
    }
}

async fn write_data(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
    system: &str,
    data: &BTreeMap<String, Option<Value>>,
) -> Result<(), SheetImportError> {
    for (data_type, value) in data {
        if let Some(value) = value {
            crate::systems::validate_actor_system_data(system, data_type, value)
                .map_err(|e| SheetImportError::Invalid(format!("{data_type}: {e}")))?;
        }
    }
    let get = |t: &str| data.get(t).cloned().flatten();
    let (a, r, p, t, s) = (
        get("ability_data"),
        get("resource_data"),
        get("proficiency_data"),
        get("trait_data"),
        get("spell_data"),
    );
    let updated = sqlx::query!(
        "UPDATE world_actor_system_data SET ability_data = $2, resource_data = $3,
             proficiency_data = $4, trait_data = $5, spell_data = $6, updated_by = $7,
             updated_at = $8
         WHERE actor_id = $1",
        actor_id,
        a,
        r,
        p,
        t,
        s,
        user_id,
        Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?
    .rows_affected();
    if updated == 0 && data.values().any(Option::is_some) {
        sqlx::query!(
            "INSERT INTO world_actor_system_data (actor_id, game_system_id, ability_data,
                 resource_data, proficiency_data, trait_data, spell_data, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
            actor_id,
            system,
            a,
            r,
            p,
            t,
            s,
            user_id,
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    }
    Ok(())
}

/// Where a snapshot's link points now: staged content adopted since points
/// at what it became. `None` when what it pointed at is gone.
async fn resolve(
    conn: &mut sqlx::PgConnection,
    world: Option<Uuid>,
    staged_id: Option<Uuid>,
    item: bool,
) -> Result<Option<(Option<Uuid>, Option<Uuid>)>, SheetImportError> {
    if let Some(id) = staged_id {
        let row = sqlx::query!(
            r#"SELECT state AS "state: StagedState", adopted_ability_id, adopted_item_id
               FROM world_staged_content WHERE id = $1 LIMIT 1"#,
            id,
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(db)?
        .map(|row| (row.state, row.adopted_ability_id, row.adopted_item_id));
        return Ok(match row {
            None => None,
            Some((StagedState::Adopted, ability, adopted_item)) => {
                match if item { adopted_item } else { ability } {
                    Some(adopted) => Some((Some(adopted), None)),
                    None => Some((None, Some(id))),
                }
            }
            Some(_) => Some((None, Some(id))),
        });
    }
    let Some(id) = world else {
        return Ok(Some((None, None)));
    };
    let exists = if item {
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_items WHERE id = $1) AS "exists!""#,
            id,
        )
        .fetch_one(&mut *conn)
        .await
    } else {
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_abilities WHERE id = $1) AS "exists!""#,
            id,
        )
        .fetch_one(&mut *conn)
        .await
    }
    .map_err(db)?;
    Ok(exists.then_some((Some(id), None)))
}

async fn restore_abilities(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
    current: &ActorState,
    restored: &ActorState,
    keep_uses: bool,
) -> Result<Vec<Uuid>, SheetImportError> {
    let keep: Vec<Uuid> = restored.abilities.iter().map(|l| l.id).collect();
    sqlx::query!(
        "DELETE FROM world_actor_abilities WHERE actor_id = $1 AND id <> ALL($2)",
        actor_id,
        &keep[..],
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    let now: BTreeMap<Uuid, &AbilityLink> = current.abilities.iter().map(|l| (l.id, l)).collect();
    let mut written = Vec::new();
    for link in &restored.abilities {
        let Some((ability_id, staged_id)) =
            resolve(conn, link.ability_id, link.staged_id, false).await?
        else {
            continue;
        };
        let uses_used = match now.get(&link.id) {
            Some(current) if keep_uses => current.uses_used,
            _ => link.uses_used,
        };
        if now.contains_key(&link.id) {
            sqlx::query!(
                "UPDATE world_actor_abilities SET ability_id = $2, staged_id = $3,
                     ability_name_snapshot = $4, prepared = $5, granted_by = $6,
                     uses_max = $7, uses_used = $8, recharge = $9, updated_at = $10,
                     choice = $11, details = $12, attack = $13
                 WHERE id = $1",
                link.id,
                ability_id,
                staged_id,
                link.name,
                link.prepared,
                link.granted_by,
                link.uses_max,
                uses_used,
                link.recharge,
                Utc::now().naive_utc(),
                link.choice,
                link.details,
                link.attack,
            )
            .execute(&mut *conn)
            .await
        } else {
            sqlx::query!(
                "INSERT INTO world_actor_abilities (id, actor_id, ability_id, staged_id,
                     ability_name_snapshot, prepared, granted_by, uses_max, uses_used, recharge,
                     choice, details, attack)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
                link.id,
                actor_id,
                ability_id,
                staged_id,
                link.name,
                link.prepared,
                link.granted_by,
                link.uses_max,
                uses_used,
                link.recharge,
                link.choice,
                link.details,
                link.attack,
            )
            .execute(&mut *conn)
            .await
        }
        .map_err(db)?;
        written.push(link.id);
    }
    Ok(written)
}

async fn restore_inventory(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    actor_id: Uuid,
    current: &ActorState,
    restored: &ActorState,
) -> Result<Vec<Uuid>, SheetImportError> {
    let keep: Vec<Uuid> = restored.inventory.iter().map(|l| l.id).collect();
    sqlx::query!(
        "DELETE FROM world_actor_inventory WHERE actor_id = $1 AND id <> ALL($2)",
        actor_id,
        &keep[..],
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?;
    let now: BTreeSet<Uuid> = current.inventory.iter().map(|l| l.id).collect();
    let mut written = Vec::new();
    for link in &restored.inventory {
        let InventoryLink {
            id,
            item_id,
            staged_id,
            name,
            quantity,
            equipped,
            attuned,
            attack,
        } = link;
        let Some((item_id, staged_id)) = resolve(conn, *item_id, *staged_id, true).await? else {
            continue;
        };
        if now.contains(id) {
            sqlx::query!(
                "UPDATE world_actor_inventory SET item_id = $2, staged_id = $3,
                     item_name_snapshot = $4, quantity = $5, equipped = $6, attuned = $7,
                     updated_by = $8, updated_at = $9, attack = $10
                 WHERE id = $1",
                *id,
                item_id,
                staged_id,
                name,
                quantity,
                equipped,
                attuned,
                user_id,
                Utc::now().naive_utc(),
                attack.as_ref(),
            )
            .execute(&mut *conn)
            .await
        } else {
            sqlx::query!(
                "INSERT INTO world_actor_inventory (id, actor_id, created_by, item_id, staged_id,
                     item_name_snapshot, quantity, equipped, attuned, updated_by, attack)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $3, $10)",
                *id,
                actor_id,
                user_id,
                item_id,
                staged_id,
                name,
                quantity,
                equipped,
                attuned,
                attack.as_ref(),
            )
            .execute(&mut *conn)
            .await
        }
        .map_err(db)?;
        written.push(*id);
    }
    Ok(written)
}

#[cfg(test)]
#[path = "rollback_tests.rs"]
mod tests;
