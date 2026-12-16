//! The AI-assisted tag (spec 107 US2, FR-009, FR-010, FR-042).
//!
//! An assistant's write records three things in one transaction: the tag
//! on the content (`content_ai_provenance`), the write itself with its size
//! (`content_ai_writes`), and, in a world, event 45 as the person, so every
//! client hears of it. A person editing assisted content afterwards is added
//! to the tag; nothing ever removes the tag but deleting the content.

use std::collections::HashMap;

use chrono::{NaiveDateTime, Utc};
use diesel::prelude::*;
use diesel::result::Error as DieselError;
use serde_json::json;
use uuid::Uuid;

use super::models::{ContentAiProvenance, NewContentAiProvenance, NewContentAiWrite};
use crate::schema::{content_ai_provenance, content_ai_writes, world_lore_revisions};
use crate::world_events::{EVENT_CODE_ASSISTANT_WROTE, record_world_event, record_world_event_pg};

/// What kind of content a tag sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    LoreEntry,
    Actor,
    Item,
    Ability,
    CollectionEntry,
    Objective,
    ObjectiveTask,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::LoreEntry,
        Kind::Actor,
        Kind::Item,
        Kind::Ability,
        Kind::CollectionEntry,
        Kind::Objective,
        Kind::ObjectiveTask,
    ];

    /// As stored, and as an `@mcp(writes:)` names it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::LoreEntry => "lore_entry",
            Kind::Actor => "actor",
            Kind::Item => "item",
            Kind::Ability => "ability",
            Kind::CollectionEntry => "collection_entry",
            Kind::Objective => "objective",
            Kind::ObjectiveTask => "objective_task",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == raw)
    }
}

/// One write an assistant made.
#[derive(Debug, Clone)]
pub struct AssistantWrite<'a> {
    pub kind: Kind,
    pub content_id: Uuid,
    /// `None` for a collection entry, which lives on an account's shelf.
    pub world_id: Option<Uuid>,
    pub connection_id: Option<Uuid>,
    pub user_id: Uuid,
    pub client_name: &'a str,
    pub tool: &'a str,
    /// The size of what was written: the call's argument JSON.
    pub bytes: usize,
    /// When the call began: a lore revision the person made since then is
    /// this write's.
    pub since: NaiveDateTime,
}

fn graphql_failure(e: async_graphql::Error) -> DieselError {
    DieselError::QueryBuilderError(e.message.into())
}

/// Records `write`: the tag, the write and (in a world) event 45. Returns the
/// write's id. On Diesel for `graphql/ai_assisted_tests.rs` until it moves to
/// [`record_assistant_write_pg`] (spec 109).
pub fn record_assistant_write(
    conn: &mut PgConnection,
    write: &AssistantWrite<'_>,
) -> QueryResult<i64> {
    conn.transaction(|conn| {
        let event_id = match write.world_id {
            Some(world_id) => Some(
                record_world_event(
                    conn,
                    world_id,
                    EVENT_CODE_ASSISTANT_WROTE,
                    Some(json!({
                        "kind": write.kind.as_str(),
                        "contentId": write.content_id,
                        "client": write.client_name,
                    })),
                    write.user_id,
                )
                .map_err(graphql_failure)?,
            ),
            None => None,
        };
        let write_id: i64 = diesel::insert_into(content_ai_writes::table)
            .values(NewContentAiWrite {
                kind: write.kind.as_str(),
                content_id: write.content_id,
                world_id: write.world_id,
                connection_id: write.connection_id,
                user_id: write.user_id,
                client_name: write.client_name,
                tool: write.tool,
                bytes: i32::try_from(write.bytes).unwrap_or(i32::MAX),
                world_event_id: event_id,
            })
            .returning(content_ai_writes::id)
            .get_result(conn)?;
        diesel::insert_into(content_ai_provenance::table)
            .values(NewContentAiProvenance {
                kind: write.kind.as_str(),
                content_id: write.content_id,
                world_id: write.world_id,
                client_name: write.client_name,
                assisted_for: Some(write.user_id),
                last_client_name: write.client_name,
            })
            .on_conflict((
                content_ai_provenance::kind,
                content_ai_provenance::content_id,
            ))
            .do_update()
            .set((
                content_ai_provenance::last_client_name.eq(write.client_name),
                content_ai_provenance::last_assisted_at.eq(Utc::now()),
            ))
            .execute(conn)?;
        if write.kind == Kind::LoreEntry {
            let newest: Option<Uuid> = world_lore_revisions::table
                .filter(world_lore_revisions::lore_entry_id.eq(write.content_id))
                .filter(world_lore_revisions::author_id.eq(write.user_id))
                .filter(world_lore_revisions::created_at.ge(write.since))
                .order(world_lore_revisions::created_at.desc())
                .select(world_lore_revisions::id)
                .first(conn)
                .optional()?;
            if let Some(revision) = newest {
                diesel::update(world_lore_revisions::table.find(revision))
                    .set(world_lore_revisions::via_assistant_write_id.eq(write_id))
                    .execute(conn)?;
            }
        }
        Ok(write_id)
    })
}

/// [`record_assistant_write`] through sqlx (spec 109): the same three
/// records in one transaction.
pub async fn record_assistant_write_pg(
    conn: &mut sqlx::PgConnection,
    write: &AssistantWrite<'_>,
) -> Result<i64, sqlx::Error> {
    use sqlx::Connection as _;
    let mut tx = conn.begin().await?;
    let event_id = match write.world_id {
        Some(world_id) => Some(
            record_world_event_pg(
                &mut tx,
                world_id,
                EVENT_CODE_ASSISTANT_WROTE,
                Some(json!({
                    "kind": write.kind.as_str(),
                    "contentId": write.content_id,
                    "client": write.client_name,
                })),
                write.user_id,
            )
            .await
            .map_err(|e| sqlx::Error::Protocol(e.message))?,
        ),
        None => None,
    };
    let write_id = sqlx::query_scalar!(
        "INSERT INTO content_ai_writes
           (kind, content_id, world_id, connection_id, user_id, client_name, tool, bytes,
            world_event_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id",
        write.kind.as_str(),
        write.content_id,
        write.world_id,
        write.connection_id,
        write.user_id,
        write.client_name,
        write.tool,
        i32::try_from(write.bytes).unwrap_or(i32::MAX),
        event_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO content_ai_provenance
           (kind, content_id, world_id, client_name, assisted_for, last_client_name)
         VALUES ($1, $2, $3, $4, $5, $4)
         ON CONFLICT (kind, content_id)
         DO UPDATE SET last_client_name = $4, last_assisted_at = $6",
        write.kind.as_str(),
        write.content_id,
        write.world_id,
        write.client_name,
        write.user_id,
        Utc::now(),
    )
    .execute(&mut *tx)
    .await?;
    if write.kind == Kind::LoreEntry {
        let newest = sqlx::query_scalar!(
            "SELECT id FROM world_lore_revisions
             WHERE lore_entry_id = $1 AND author_id = $2 AND created_at >= $3
             ORDER BY created_at DESC LIMIT 1",
            write.content_id,
            write.user_id,
            write.since,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(revision) = newest {
            sqlx::query!(
                "UPDATE world_lore_revisions SET via_assistant_write_id = $1 WHERE id = $2",
                write_id,
                revision,
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(write_id)
}

/// A person edited content outside an assistant. Where the content carries
/// the tag, they join its editors (once, in order). Returns whether it did.
/// On Diesel for `graphql/ai_assisted_tests.rs` until it moves to
/// [`record_human_edit_pg`] (spec 109).
pub fn record_human_edit(
    conn: &mut PgConnection,
    kind: Kind,
    content_id: Uuid,
    editor: Uuid,
) -> QueryResult<bool> {
    let changed = diesel::sql_query(
        "UPDATE content_ai_provenance \
         SET edited_by = CASE WHEN $3 = ANY(edited_by) THEN edited_by \
                              ELSE array_append(edited_by, $3) END, \
             last_human_edit_at = now() \
         WHERE kind = $1 AND content_id = $2",
    )
    .bind::<diesel::sql_types::Text, _>(kind.as_str())
    .bind::<diesel::sql_types::Uuid, _>(content_id)
    .bind::<diesel::sql_types::Uuid, _>(editor)
    .execute(conn)?;
    Ok(changed > 0)
}

/// [`record_human_edit`] through sqlx (spec 109).
pub async fn record_human_edit_pg(
    conn: &mut sqlx::PgConnection,
    kind: Kind,
    content_id: Uuid,
    editor: Uuid,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query!(
        "UPDATE content_ai_provenance
         SET edited_by = CASE WHEN $3 = ANY(edited_by) THEN edited_by
                              ELSE array_append(edited_by, $3) END,
             last_human_edit_at = now()
         WHERE kind = $1 AND content_id = $2",
        kind.as_str(),
        content_id,
        editor,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(changed > 0)
}

/// The content is gone: so is its tag. Its writes stay, as the measure of
/// what was written.
pub async fn forget(
    conn: &mut sqlx::PgConnection,
    kind: Kind,
    content_id: Uuid,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "DELETE FROM content_ai_provenance WHERE kind = $1 AND content_id = $2",
        kind.as_str(),
        content_id,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// Content was copied: the copy carries the original's tag.
pub async fn copy_provenance(
    conn: &mut sqlx::PgConnection,
    kind: Kind,
    from: Uuid,
    to: Uuid,
    to_world: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "INSERT INTO content_ai_provenance
           (kind, content_id, world_id, client_name, assisted_for, last_client_name,
            edited_by, first_at, last_assisted_at, last_human_edit_at)
         SELECT kind, $3, $4, client_name, assisted_for, last_client_name,
                edited_by, first_at, last_assisted_at, last_human_edit_at
         FROM content_ai_provenance WHERE kind = $1 AND content_id = $2
         ON CONFLICT (kind, content_id) DO NOTHING",
        kind.as_str(),
        from,
        to,
        to_world,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// The tags on `ids`, for a batch loader.
pub async fn load(
    conn: &mut sqlx::PgConnection,
    kind: Kind,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, ContentAiProvenance>, sqlx::Error> {
    Ok(sqlx::query_as!(
        ContentAiProvenance,
        r#"SELECT kind, content_id, world_id, client_name, assisted_for, last_client_name,
                  edited_by AS "edited_by: Vec<Option<Uuid>>",
                  first_at, last_assisted_at, last_human_edit_at
           FROM content_ai_provenance WHERE kind = $1 AND content_id = ANY($2)"#,
        kind.as_str(),
        ids,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.content_id, row))
    .collect())
}

/// The id of what a write of `kind` through `tool` wrote: the argument naming content of its kind,
/// else its result's `id`.
pub fn content_id(
    kind: Kind,
    tool: &str,
    data: &serde_json::Value,
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Option<Uuid> {
    let result = data.get(tool);
    let argument = match kind {
        Kind::LoreEntry => ["loreEntryId", "entryId"].as_slice(),
        Kind::Actor => &["actorId"],
        Kind::Item => &["itemId"],
        Kind::Ability => &["abilityId"],
        Kind::Objective => &["objectiveId"],
        Kind::ObjectiveTask => &["taskId"],
        Kind::CollectionEntry => &["entryId"],
    };
    let from_arguments = || {
        let input = arguments
            .get("input")
            .and_then(serde_json::Value::as_object);
        argument
            .iter()
            .find_map(|name| {
                arguments
                    .get(*name)
                    .or_else(|| input.and_then(|i| i.get(*name)))
                    .and_then(serde_json::Value::as_str)
            })
            // `updateObjective(id:)` names its content with a bare `id`;
            // `updatePlannedReward(id:)` names a reward, not its objective.
            .or_else(|| {
                bare_names_content(kind, tool)
                    .then(|| arguments.get("id").and_then(serde_json::Value::as_str))
                    .flatten()
            })
    };
    // The argument first: an effect or a tag answers with its own id, not
    // the content's. Then the content's id in the answer (an effect edited
    // by its own id answers with `itemId`). A create has neither, and
    // answers with its id.
    let from_result = || {
        argument
            .iter()
            .find_map(|name| result.and_then(|r| r.get(*name)))
            .or_else(|| result.and_then(|r| r.get("id")))
            .and_then(serde_json::Value::as_str)
    };
    from_arguments()
        .or_else(from_result)
        .and_then(|s| Uuid::parse_str(s).ok())
}

#[cfg(test)]
#[path = "provenance_tests.rs"]
mod tests;

/// Whether a tool's bare `id` is the content it writes, not some part of it.
fn bare_names_content(kind: Kind, tool: &str) -> bool {
    use super::reach::{BARE_ID, IdKind};
    match BARE_ID.iter().find(|(t, _)| *t == tool) {
        None => true,
        Some((_, named)) => matches!(
            (kind, named),
            (Kind::Objective, IdKind::Objective)
                | (Kind::LoreEntry, IdKind::LoreEntry)
                | (Kind::Actor, IdKind::Actor)
                | (Kind::Item, IdKind::Item)
                | (Kind::Ability, IdKind::Ability)
                | (Kind::ObjectiveTask, IdKind::Task)
        ),
    }
}
