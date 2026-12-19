//! Deciding on what players brought (spec 048 FR-033 to FR-036c): adopt,
//! adopt all, decline and revisit, for the GM and a Trusted Player only.
//!
//! An adoption writes the world's own row, origin `Uploaded` and made by the
//! player who brought it, and repoints every link to the piece at it, so no
//! character holds a second copy (FR-034). Every decision records event 41,
//! the withdrawing event the report's staleness check compares against.

use chrono::Utc;
use serde_json::{Value, json};
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::{StagedContent, StagedState, require_manages_content_pg};
use crate::auth::world_membership::ManagesContentError;
use crate::compendium::origin::ContentOrigin;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::sheet_import::error::SheetImportError;
use crate::sheet_import::records::{Person, person_pg};
use crate::sheet_import::telemetry;
use crate::world_events::{EVENT_CODE_STAGED_CONTENT_DECIDED, record_world_event_pg};

/// A piece as the queue shows it.
#[derive(Debug, Clone)]
pub struct StagedView {
    pub piece: StagedContent,
    pub brought_by: Person,
    /// Every actor linking it, by id and name.
    pub actors: Vec<(Uuid, String)>,
    pub decided_by: Option<Person>,
}

fn db(error: impl std::fmt::Display) -> SheetImportError {
    SheetImportError::Database(error.to_string())
}

fn refused(error: ManagesContentError) -> SheetImportError {
    match error {
        ManagesContentError::Database(message) => SheetImportError::Database(message),
        other => SheetImportError::Forbidden(other.to_string()),
    }
}

fn not_found() -> SheetImportError {
    SheetImportError::Forbidden("There is no such piece at this table.".into())
}

/// The piece, locked for the decision, after the caller's rule is checked.
async fn load_for_decision(
    conn: &mut PgConnection,
    user_id: Uuid,
    staged_id: Uuid,
) -> Result<StagedContent, SheetImportError> {
    let piece = sqlx::query_as!(
        StagedContent,
        r#"SELECT id, world_id, player_user_id, kind, name, normalized_name, content_hash,
                  field_values, origin AS "origin: ContentOrigin", state AS "state: StagedState",
                  differs_from, first_actor_id, adopted_ability_id, adopted_item_id,
                  decided_by, decided_at, created_at, created_by, updated_by
           FROM world_staged_content WHERE id = $1 LIMIT 1 FOR UPDATE"#,
        staged_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?
    .ok_or_else(not_found)?;
    require_manages_content_pg(conn, piece.world_id, user_id)
        .await
        .map_err(|e| match e {
            ManagesContentError::NotAMember => not_found(),
            other => refused(other),
        })?;
    refuse_if_paused_pg(conn, piece.world_id).await?;
    Ok(piece)
}

/// The actors linking a piece, by id.
async fn linked_actors(conn: &mut PgConnection, staged_id: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut ids = sqlx::query_scalar!(
        "SELECT actor_id FROM world_actor_abilities WHERE staged_id = $1",
        staged_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    ids.extend(
        sqlx::query_scalar!(
            "SELECT actor_id FROM world_actor_inventory WHERE staged_id = $1",
            staged_id,
        )
        .fetch_all(&mut *conn)
        .await?,
    );
    ids.sort();
    ids.dedup();
    Ok(ids)
}

async fn record_decision(
    conn: &mut PgConnection,
    user_id: Uuid,
    piece: &StagedContent,
    state: &str,
    actor_ids: &[Uuid],
) -> Result<(), SheetImportError> {
    record_world_event_pg(
        conn,
        piece.world_id,
        EVENT_CODE_STAGED_CONTENT_DECIDED,
        Some(json!({ "stagedId": piece.id, "state": state, "actorIds": actor_ids })),
        user_id,
    )
    .await
    .map(|_| ())
    .map_err(|e| SheetImportError::Database(e.message))
}

fn text(fields: &Value, key: &str) -> Option<String> {
    fields
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn number(fields: &Value, key: &str) -> Option<f64> {
    let value = fields.get(key)?;
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

/// The world's own row for a piece: an item, or an ability of the piece's
/// vocabulary type. Returns (ability id, item id).
async fn write_world_row(
    conn: &mut PgConnection,
    user_id: Uuid,
    piece: &StagedContent,
) -> Result<(Option<Uuid>, Option<Uuid>), SheetImportError> {
    let fields = &piece.field_values;
    let description = text(fields, "description");
    if piece.kind == "item" {
        let id = sqlx::query_scalar!(
            "INSERT INTO world_items (world_id, name, description, icon_asset_id, created_by,
                 origin, weight)
             VALUES ($1, $2, $3, NULL, $4, $5, $6)
             RETURNING id",
            piece.world_id,
            piece.name,
            description,
            piece.player_user_id,
            ContentOrigin::Uploaded as ContentOrigin,
            number(fields, "weight"),
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(db)?;
        return Ok((None, Some(id)));
    }
    let grade = number(fields, "level")
        .filter(|level| (0.0..=99.0).contains(level))
        .map(|level| level as i32);
    let classification: String = piece.kind.chars().take(16).collect();
    let id = sqlx::query_scalar!(
        "INSERT INTO world_abilities (world_id, name, description, classification, grade,
             gm_only, created_by, updated_by, origin)
         VALUES ($1, $2, $3, $4, $5, false, $6, $7, $8)
         RETURNING id",
        piece.world_id,
        piece.name,
        description,
        classification,
        grade,
        piece.player_user_id,
        user_id,
        ContentOrigin::Uploaded as ContentOrigin,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    Ok((Some(id), None))
}

/// Adopt one locked, undecided-or-declined piece: the world row, the links
/// repointed, the state, the event.
async fn adopt_locked(
    conn: &mut PgConnection,
    user_id: Uuid,
    piece: StagedContent,
) -> Result<StagedContent, SheetImportError> {
    if piece.state == StagedState::Adopted {
        return Ok(piece);
    }
    let actor_ids = linked_actors(conn, piece.id).await.map_err(db)?;
    let (ability_id, item_id) = write_world_row(conn, user_id, &piece).await?;
    super::attack::write(conn, &piece.field_values, ability_id, item_id)
        .await
        .map_err(db)?;
    let now = Utc::now().naive_utc();
    if let Some(id) = ability_id {
        sqlx::query!(
            "UPDATE world_actor_abilities SET ability_id = $2, staged_id = NULL, updated_at = $3
             WHERE staged_id = $1",
            piece.id,
            id,
            now,
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    }
    if let Some(id) = item_id {
        sqlx::query!(
            "UPDATE world_actor_inventory SET item_id = $2, staged_id = NULL, updated_by = $3,
                 updated_at = $4
             WHERE staged_id = $1",
            piece.id,
            id,
            user_id,
            now,
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    }
    let adopted = sqlx::query_as!(
        StagedContent,
        r#"UPDATE world_staged_content SET state = $2, adopted_ability_id = $3,
               adopted_item_id = $4, decided_by = $5, decided_at = $6, updated_by = $5
           WHERE id = $1
           RETURNING id, world_id, player_user_id, kind, name, normalized_name, content_hash,
                     field_values, origin AS "origin: ContentOrigin",
                     state AS "state: StagedState", differs_from, first_actor_id,
                     adopted_ability_id, adopted_item_id, decided_by, decided_at, created_at,
                     created_by, updated_by"#,
        piece.id,
        StagedState::Adopted as StagedState,
        ability_id,
        item_id,
        user_id,
        now,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    record_decision(conn, user_id, &adopted, "adopted", &actor_ids).await?;
    Ok(adopted)
}

/// Move a piece to pending or declined, with its event.
async fn set_state(
    conn: &mut PgConnection,
    user_id: Uuid,
    piece: &StagedContent,
    to: StagedState,
) -> Result<StagedContent, SheetImportError> {
    let actor_ids = linked_actors(conn, piece.id).await.map_err(db)?;
    let now = Utc::now().naive_utc();
    let row = sqlx::query_as!(
        StagedContent,
        r#"UPDATE world_staged_content SET state = $2, decided_by = $3, decided_at = $4,
               updated_by = $3
           WHERE id = $1
           RETURNING id, world_id, player_user_id, kind, name, normalized_name, content_hash,
                     field_values, origin AS "origin: ContentOrigin",
                     state AS "state: StagedState", differs_from, first_actor_id,
                     adopted_ability_id, adopted_item_id, decided_by, decided_at, created_at,
                     created_by, updated_by"#,
        piece.id,
        to as StagedState,
        user_id,
        now,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    let label = match to {
        StagedState::Declined => "declined",
        _ => "pending",
    };
    record_decision(conn, user_id, &row, label, &actor_ids).await?;
    Ok(row)
}

fn already_adopted() -> SheetImportError {
    SheetImportError::Invalid("it is in the world's books already".into())
}

/// Whether the piece is in the world's books already (`false` when there
/// is no such piece: the decision itself refuses that).
pub async fn is_adopted(
    conn: &mut PgConnection,
    staged_id: Uuid,
) -> Result<bool, SheetImportError> {
    let state = sqlx::query_scalar!(
        r#"SELECT state AS "state: StagedState" FROM world_staged_content WHERE id = $1"#,
        staged_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?;
    Ok(state == Some(StagedState::Adopted))
}

/// `adoptStagedContent`.
pub async fn adopt(
    conn: &mut PgConnection,
    user_id: Uuid,
    staged_id: Uuid,
) -> Result<StagedContent, SheetImportError> {
    let mut tx = conn.begin().await.map_err(db)?;
    let piece = load_for_decision(&mut tx, user_id, staged_id).await?;
    let adopted = adopt_locked(&mut tx, user_id, piece).await?;
    tx.commit().await.map_err(db)?;
    telemetry::record_decision("adopt", 1);
    Ok(adopted)
}

/// `adoptAllStagedContent`: the player's pending pieces as they stand now,
/// in one transaction. Anything staged afterwards stays pending (FR-033a).
pub async fn adopt_all(
    conn: &mut PgConnection,
    user_id: Uuid,
    world_id: Uuid,
    player_id: Uuid,
) -> Result<Vec<StagedContent>, SheetImportError> {
    let mut tx = conn.begin().await.map_err(db)?;
    require_manages_content_pg(&mut tx, world_id, user_id)
        .await
        .map_err(refused)?;
    refuse_if_paused_pg(&mut tx, world_id).await?;
    let pieces = sqlx::query_as!(
        StagedContent,
        r#"SELECT id, world_id, player_user_id, kind, name, normalized_name, content_hash,
                  field_values, origin AS "origin: ContentOrigin", state AS "state: StagedState",
                  differs_from, first_actor_id, adopted_ability_id, adopted_item_id,
                  decided_by, decided_at, created_at, created_by, updated_by
           FROM world_staged_content
           WHERE world_id = $1 AND player_user_id = $2 AND state = $3
           ORDER BY created_at ASC, id ASC
           FOR UPDATE"#,
        world_id,
        player_id,
        StagedState::Pending as StagedState,
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db)?;
    let mut adopted = Vec::with_capacity(pieces.len());
    for piece in pieces {
        adopted.push(adopt_locked(&mut tx, user_id, piece).await?);
    }
    tx.commit().await.map_err(db)?;
    telemetry::record_decision("adopt_all", adopted.len());
    Ok(adopted)
}

/// `declineStagedContent`. An adopted piece is the world's now, and is
/// managed in the compendium instead.
pub async fn decline(
    conn: &mut PgConnection,
    user_id: Uuid,
    staged_id: Uuid,
) -> Result<StagedContent, SheetImportError> {
    let mut tx = conn.begin().await.map_err(db)?;
    let piece = load_for_decision(&mut tx, user_id, staged_id).await?;
    let row = match piece.state {
        StagedState::Adopted => Err(already_adopted()),
        StagedState::Declined => Ok(piece),
        StagedState::Pending => set_state(&mut tx, user_id, &piece, StagedState::Declined).await,
    }?;
    tx.commit().await.map_err(db)?;
    telemetry::record_decision("decline", 1);
    Ok(row)
}

/// `revisitStagedContent`: a declined piece goes back to pending, or
/// straight to adopted (FR-036b).
pub async fn revisit(
    conn: &mut PgConnection,
    user_id: Uuid,
    staged_id: Uuid,
    to: StagedState,
) -> Result<StagedContent, SheetImportError> {
    let mut tx = conn.begin().await.map_err(db)?;
    let piece = load_for_decision(&mut tx, user_id, staged_id).await?;
    if piece.state != StagedState::Declined {
        return Err(SheetImportError::Invalid(
            "only a declined piece can be revisited".into(),
        ));
    }
    let row = match to {
        StagedState::Adopted => adopt_locked(&mut tx, user_id, piece).await,
        StagedState::Pending => set_state(&mut tx, user_id, &piece, StagedState::Pending).await,
        StagedState::Declined => Ok(piece),
    }?;
    tx.commit().await.map_err(db)?;
    telemetry::record_decision("revisit", 1);
    Ok(row)
}

/// `stagedContent`: everything for the GM and a Trusted Player; a Player
/// sees only what they brought.
///
/// Each filter is a parameter that is either NULL (no filter) or the value,
/// so the query keeps one checked shape.
pub async fn list(
    conn: &mut PgConnection,
    viewer: Uuid,
    world_id: Uuid,
    state: Option<StagedState>,
    player: Option<Uuid>,
) -> Result<Vec<StagedContent>, SheetImportError> {
    let manages = match require_manages_content_pg(conn, world_id, viewer).await {
        Ok(_) => true,
        Err(ManagesContentError::NotPermitted) => false,
        Err(other) => return Err(refused(other)),
    };
    // A Game Master's assistant connected as their character reads the
    // queue as that character's player would (spec 107 R6): what they
    // brought onto that character, and nothing a Game Master staged
    // elsewhere (spec 119 T090).
    let character = crate::auth::viewer::reading_as_character();
    let only_own = !manages || character.is_some();
    let pieces = sqlx::query_as!(
        StagedContent,
        r#"SELECT id, world_id, player_user_id, kind, name, normalized_name, content_hash,
                  field_values, origin AS "origin: ContentOrigin", state AS "state: StagedState",
                  differs_from, first_actor_id, adopted_ability_id, adopted_item_id,
                  decided_by, decided_at, created_at, created_by, updated_by
           FROM world_staged_content
           WHERE world_id = $1
             AND ($2::uuid IS NULL OR player_user_id = $2)
             AND ($3::uuid IS NULL OR player_user_id = $3)
             AND ($4::"StagedState" IS NULL OR state = $4)
           ORDER BY created_at ASC, id ASC"#,
        world_id,
        only_own.then_some(viewer),
        player,
        state as Option<StagedState>,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db)?;
    let Some(character) = character else {
        return Ok(pieces);
    };
    let mut mine = Vec::with_capacity(pieces.len());
    for piece in pieces {
        if linked_actors(conn, piece.id)
            .await
            .map_err(db)?
            .contains(&character)
        {
            mine.push(piece);
        }
    }
    Ok(mine)
}

/// A piece with the people and actors the queue names.
pub async fn view(
    conn: &mut PgConnection,
    piece: StagedContent,
) -> Result<StagedView, SheetImportError> {
    let actor_ids = linked_actors(conn, piece.id).await.map_err(db)?;
    let mut actors: Vec<(Uuid, String)> = sqlx::query!(
        "SELECT id, label FROM world_actors WHERE id = ANY($1)",
        &actor_ids[..],
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db)?
    .into_iter()
    .map(|row| (row.id, row.label))
    .collect();
    actors.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    let brought_by = person_pg(conn, piece.player_user_id).await.map_err(db)?;
    let decided_by = match piece.decided_by {
        Some(id) => Some(person_pg(conn, id).await.map_err(db)?),
        None => None,
    };
    Ok(StagedView {
        brought_by,
        decided_by,
        actors,
        piece,
    })
}

/// The pieces as the queue shows them.
pub async fn views(
    conn: &mut PgConnection,
    pieces: Vec<StagedContent>,
) -> Result<Vec<StagedView>, SheetImportError> {
    let mut out = Vec::with_capacity(pieces.len());
    for piece in pieces {
        out.push(view(conn, piece).await?);
    }
    Ok(out)
}

/// A decision or a read, boxed so it can borrow the connection [`run`] gives it.
pub type Work<'c> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Vec<StagedContent>, SheetImportError>> + Send + 'c>,
>;

/// Run a decision or a read on a pooled connection, and return the pieces as
/// the queue shows them.
pub async fn run<F>(
    state: &crate::state::AppState,
    work: F,
) -> Result<Vec<StagedView>, SheetImportError>
where
    F: for<'c> FnOnce(&'c mut PgConnection) -> Work<'c>,
{
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let pieces = work(&mut conn).await?;
    views(&mut conn, pieces).await
}
