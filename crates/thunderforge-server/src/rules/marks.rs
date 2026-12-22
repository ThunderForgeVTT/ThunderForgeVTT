//! Spec 126 R13: a Game Master's "needs a ruling" on a rules entry. A mark
//! only ever lowers a status (FR-032), and the table hears of it
//! (`RULES_MARK_CHANGED`).

use uuid::Uuid;

use crate::world_events::{
    EVENT_CODE_RULES_MARK_CHANGED, record_world_event_pg, rules_mark_changed_payload,
};

/// What a mark may name.
pub const MARK_KINDS: &[&str] = &["ability", "item", "compendium_entry", "condition"];

#[derive(Debug)]
pub enum MarkRefusal {
    NotGm,
    UnknownKind,
    NoteTooLong,
    Failed(String),
}

impl From<sqlx::Error> for MarkRefusal {
    fn from(e: sqlx::Error) -> Self {
        MarkRefusal::Failed(e.to_string())
    }
}

impl MarkRefusal {
    pub fn message(&self) -> String {
        match self {
            MarkRefusal::NotGm => "Only a Game Master marks rules entries".to_string(),
            MarkRefusal::UnknownKind => {
                "A mark names an ability, an item, a compendium entry or a condition".to_string()
            }
            MarkRefusal::NoteTooLong => "A mark's note is at most 500 characters".to_string(),
            MarkRefusal::Failed(_) => "Failed to change the mark".to_string(),
        }
    }
}

async fn gate(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    kind: &str,
    user_id: Uuid,
    is_admin: bool,
) -> Result<(), MarkRefusal> {
    if !crate::auth::world_membership::actor_in_world_pg(&mut *conn, user_id, is_admin, world_id)
        .await
        .runs_the_world()
    {
        return Err(MarkRefusal::NotGm);
    }
    if !MARK_KINDS.contains(&kind) {
        return Err(MarkRefusal::UnknownKind);
    }
    Ok(())
}

/// Mark an entry "needs a ruling", or change its note.
pub async fn set_mark_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    kind: &str,
    entry_id: &str,
    note: Option<&str>,
    user_id: Uuid,
    is_admin: bool,
) -> Result<(), MarkRefusal> {
    gate(&mut *conn, world_id, kind, user_id, is_admin).await?;
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > 500) {
        return Err(MarkRefusal::NoteTooLong);
    }
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_rules_marks (world_id, entry_kind, entry_id, note, created_by,
             updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5, $6, $6)
         ON CONFLICT (world_id, entry_kind, entry_id)
         DO UPDATE SET note = EXCLUDED.note, updated_by = EXCLUDED.updated_by,
             updated_at = EXCLUDED.updated_at",
        world_id,
        kind,
        entry_id,
        note,
        user_id,
        now,
    )
    .execute(&mut *conn)
    .await?;
    announce(conn, world_id, kind, entry_id, user_id).await
}

/// Take a mark away. Nothing to take is not an error, and says nothing.
pub async fn clear_mark_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    kind: &str,
    entry_id: &str,
    user_id: Uuid,
    is_admin: bool,
) -> Result<(), MarkRefusal> {
    gate(&mut *conn, world_id, kind, user_id, is_admin).await?;
    let gone = sqlx::query!(
        "DELETE FROM world_rules_marks
         WHERE world_id = $1 AND entry_kind = $2 AND entry_id = $3",
        world_id,
        kind,
        entry_id,
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if gone == 0 {
        return Ok(());
    }
    announce(conn, world_id, kind, entry_id, user_id).await
}

async fn announce(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    kind: &str,
    entry_id: &str,
    user_id: Uuid,
) -> Result<(), MarkRefusal> {
    record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_RULES_MARK_CHANGED,
        Some(rules_mark_changed_payload(kind, entry_id)),
        user_id,
    )
    .await
    .map_err(|e| MarkRefusal::Failed(format!("{e:?}")))?;
    Ok(())
}
