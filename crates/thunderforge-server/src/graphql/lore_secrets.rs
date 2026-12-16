//! Spec 108 US4: secrets inside an entry, and a player's own notes.
//!
//! A secret is a `:::secret <key>` block (see `markdown::blocks`). Whoever
//! runs the world sees every secret; a player sees one once it has been
//! shown to the party or to a character they hold. Showing reuses
//! `world_reveals` with the kind `lore_secret` (research R3), and every
//! showing and taking back is kept in `world_reveal_log`, since taking back
//! deletes the reveal.

use std::collections::HashSet;

use async_graphql::{
    Context, Error, ErrorExtensions, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use sqlx::Connection;
use uuid::Uuid;

use crate::auth::reveals::LORE_SECRET;
use crate::auth::viewer::Viewer;
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::blocks::{Segment, segments};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::schema::{world_reveal_log, world_reveals};
use crate::state::AppState;

/// Longest private note, in characters.
pub const MAX_NOTE_CHARS: usize = 20_000;
/// How much of a secret the Game Master's list shows.
const EXCERPT_CHARS: usize = 160;

/// One showing of a secret: to the party, or to one character.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreSecretReveal {
    /// Taken back with `withdrawReveal`.
    pub id: Uuid,
    pub to_actor_id: Option<Uuid>,
    pub to_actor_label: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// One line of the record of showing and taking back.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreSecretLogLine {
    pub secret_key: String,
    /// `reveal` or `withdraw`.
    pub action: String,
    pub to_actor_label: Option<String>,
    pub at: DateTime<Utc>,
}

/// One secret of an entry, as whoever runs the world sees it.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreSecret {
    pub key: String,
    pub excerpt: String,
    pub reveals: Vec<LoreSecretReveal>,
}

/// An entry's secrets and their record.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreSecrets {
    pub secrets: Vec<LoreSecret>,
    pub log: Vec<LoreSecretLogLine>,
}

/// A player's private note on an entry.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreNote {
    pub body: String,
    pub updated_at: DateTime<Utc>,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

fn only_the_gm() -> Error {
    Error::new("Only the Game Master decides who is shown a secret")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

async fn entry_world(
    conn: &mut sqlx::PgConnection,
    lore_entry_id: Uuid,
) -> GraphQLResult<(Uuid, String)> {
    sqlx::query!(
        "SELECT world_id, content FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .map(|row| (row.world_id, row.content))
    .ok_or_else(|| Error::new("lore entry not found"))
}

async fn label_of(
    conn: &mut sqlx::PgConnection,
    actor: Option<Uuid>,
) -> Result<Option<String>, sqlx::Error> {
    match actor {
        None => Ok(None),
        Some(id) => {
            sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await
        }
    }
}

/// Records that the reveal `reveal_id` is being taken back, when it is a
/// secret's. Called by `withdrawReveal` before it deletes the row.
pub fn log_secret_withdrawal(
    conn: &mut PgConnection,
    by: Uuid,
    reveal_id: Uuid,
) -> QueryResult<()> {
    let row = world_reveals::table
        .find(reveal_id)
        .filter(world_reveals::target_kind.eq(LORE_SECRET))
        .select((
            world_reveals::world_id,
            world_reveals::target_lore_entry_id,
            world_reveals::target_secret_key,
            world_reveals::to_actor_id,
        ))
        .first::<(Uuid, Option<Uuid>, Option<String>, Option<Uuid>)>(conn)
        .optional()?;
    if let Some((world_id, entry, key, to)) = row {
        diesel::insert_into(world_reveal_log::table)
            .values((
                world_reveal_log::id.eq(Uuid::now_v7()),
                world_reveal_log::world_id.eq(world_id),
                world_reveal_log::target_kind.eq(LORE_SECRET),
                world_reveal_log::target_lore_entry_id.eq(entry),
                world_reveal_log::target_secret_key.eq(key),
                world_reveal_log::to_actor_id.eq(to),
                world_reveal_log::action.eq("withdraw"),
                world_reveal_log::by_user_id.eq(by),
            ))
            .execute(conn)?;
    }
    Ok(())
}

/// [`log_secret_withdrawal`] through sqlx (spec 109).
pub async fn log_secret_withdrawal_pg(
    conn: &mut sqlx::PgConnection,
    by: Uuid,
    reveal_id: Uuid,
) -> Result<(), sqlx::Error> {
    let row = sqlx::query!(
        "SELECT world_id, target_lore_entry_id, target_secret_key, to_actor_id
         FROM world_reveals WHERE id = $1 AND target_kind = $2",
        reveal_id,
        LORE_SECRET,
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(row) = row {
        log(
            conn,
            row.world_id,
            row.target_lore_entry_id,
            row.target_secret_key.as_deref(),
            row.to_actor_id,
            "withdraw",
            by,
        )
        .await?;
    }
    Ok(())
}

async fn log(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    entry: Option<Uuid>,
    key: Option<&str>,
    to: Option<Uuid>,
    action: &str,
    by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_reveal_log
             (id, world_id, target_kind, target_lore_entry_id, target_secret_key, to_actor_id,
              action, by_user_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        Uuid::now_v7(),
        world_id,
        LORE_SECRET,
        entry,
        key,
        to,
        action,
        by,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

fn excerpt(body: &str) -> String {
    let words = crate::graphql::lore_destination::plain_text(body);
    let mut out: String = words.chars().take(EXCERPT_CHARS).collect();
    if words.chars().count() > EXCERPT_CHARS {
        out = out.trim_end().to_owned();
        out.push('…');
    }
    out
}

/// Testable core of `loreSecrets`.
pub async fn lore_secrets_pg(
    conn: &mut sqlx::PgConnection,
    viewer: &Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<LoreSecrets> {
    let (world_id, content) = entry_world(conn, lore_entry_id).await?;
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(only_the_gm());
    }
    let rows = sqlx::query!(
        "SELECT id, target_secret_key, to_actor_id, created_at FROM world_reveals
         WHERE target_kind = $1 AND target_lore_entry_id = $2
         ORDER BY to_actor_id IS NOT NULL, created_at",
        LORE_SECRET,
        lore_entry_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let mut secrets = Vec::new();
    for segment in segments(&content) {
        let Segment::Secret { key, body } = segment else {
            continue;
        };
        if key.is_empty() {
            continue;
        }
        let mut reveals = Vec::new();
        for row in &rows {
            if row.target_secret_key.as_deref() == Some(key.as_str()) {
                reveals.push(LoreSecretReveal {
                    id: row.id,
                    to_actor_id: row.to_actor_id,
                    to_actor_label: label_of(conn, row.to_actor_id).await.map_err(database)?,
                    created_at: row.created_at,
                });
            }
        }
        secrets.push(LoreSecret {
            excerpt: excerpt(&body),
            key,
            reveals,
        });
    }
    let lines = sqlx::query!(
        "SELECT target_secret_key, action, to_actor_id, at FROM world_reveal_log
         WHERE target_lore_entry_id = $1
         ORDER BY at DESC
         LIMIT 50",
        lore_entry_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let mut log = Vec::new();
    for line in lines {
        log.push(LoreSecretLogLine {
            secret_key: line.target_secret_key.unwrap_or_default(),
            action: line.action,
            to_actor_label: label_of(conn, line.to_actor_id).await.map_err(database)?,
            at: line.at,
        });
    }
    Ok(LoreSecrets { secrets, log })
}

/// Testable core of `revealLoreSecret`: shows the secret `key` of the
/// entry to the party (`to_actor_ids` empty) or to each character.
/// Showing what was shown changes nothing and records nothing.
pub async fn reveal_lore_secret_pg(
    conn: &mut sqlx::PgConnection,
    viewer: &Viewer,
    lore_entry_id: Uuid,
    key: &str,
    to_actor_ids: &[Uuid],
) -> GraphQLResult<LoreSecrets> {
    let (world_id, content) = entry_world(conn, lore_entry_id).await?;
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(only_the_gm());
    }
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)?;
    if !crate::markdown::blocks::secret_keys(&content)
        .iter()
        .any(|k| k == key)
    {
        return Err(Error::new("This entry has no such secret; save it first"));
    }
    let recipients: HashSet<Uuid> = to_actor_ids.iter().copied().collect();
    if !recipients.is_empty() {
        let ids: Vec<Uuid> = recipients.iter().copied().collect();
        let characters = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_actors
               WHERE id = ANY($1) AND world_id = $2 AND is_npc = false"#,
            &ids,
            world_id,
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(database)?;
        if characters != recipients.len() as i64 {
            return Err(Error::new("Show it to characters of this world's players"));
        }
    }
    let to: Vec<Option<Uuid>> = if recipients.is_empty() {
        vec![None]
    } else {
        recipients.into_iter().map(Some).collect()
    };
    let mut tx = conn.begin().await.map_err(database)?;
    for to_actor in to {
        let added = sqlx::query!(
            "INSERT INTO world_reveals
                 (id, world_id, target_kind, target_lore_entry_id, target_secret_key,
                  to_actor_id, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT DO NOTHING",
            Uuid::now_v7(),
            world_id,
            LORE_SECRET,
            lore_entry_id,
            key,
            to_actor,
            viewer.user_id,
        )
        .execute(&mut *tx)
        .await
        .map_err(database)?
        .rows_affected();
        if added > 0 {
            log(
                &mut tx,
                world_id,
                Some(lore_entry_id),
                Some(key),
                to_actor,
                "reveal",
                viewer.user_id,
            )
            .await
            .map_err(database)?;
        }
    }
    tx.commit().await.map_err(database)?;
    lore_secrets_pg(conn, viewer, lore_entry_id).await
}

/// Testable core of `myLoreNote`: the caller's own note, if they may see
/// the entry.
pub async fn my_lore_note_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<Option<LoreNote>> {
    if !crate::auth::lore_visibility::is_lore_visible_pg(conn, viewer, lore_entry_id)
        .await
        .map_err(database)?
    {
        return Ok(None);
    }
    sqlx::query_as!(
        LoreNote,
        "SELECT body, updated_at FROM world_lore_player_notes
         WHERE lore_entry_id = $1 AND user_id = $2",
        lore_entry_id,
        viewer.user_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)
}

/// Testable core of `setMyLoreNote`. An empty body removes the note.
pub async fn set_my_lore_note_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    lore_entry_id: Uuid,
    body: &str,
) -> GraphQLResult<Option<LoreNote>> {
    if body.chars().count() > MAX_NOTE_CHARS {
        return Err(Error::new(format!(
            "A note holds at most {MAX_NOTE_CHARS} characters"
        )));
    }
    if !crate::auth::lore_visibility::is_lore_visible_pg(conn, viewer, lore_entry_id)
        .await
        .map_err(database)?
    {
        return Err(Error::new("lore entry not found"));
    }
    let (world_id, _) = entry_world(conn, lore_entry_id).await?;
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)?;
    if body.trim().is_empty() {
        sqlx::query!(
            "DELETE FROM world_lore_player_notes WHERE lore_entry_id = $1 AND user_id = $2",
            lore_entry_id,
            viewer.user_id,
        )
        .execute(&mut *conn)
        .await
        .map_err(database)?;
        return Ok(None);
    }
    let now = Utc::now();
    sqlx::query!(
        "INSERT INTO world_lore_player_notes (lore_entry_id, user_id, body, updated_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (lore_entry_id, user_id)
         DO UPDATE SET body = EXCLUDED.body, updated_at = EXCLUDED.updated_at",
        lore_entry_id,
        viewer.user_id,
        body,
        now,
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    Ok(Some(LoreNote {
        body: body.to_owned(),
        updated_at: now,
    }))
}

async fn connection(state: &AppState) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg).await.map_err(database)
}

async fn viewer_for_entry(ctx: &Context<'_>, lore_entry_id: Uuid) -> GraphQLResult<Viewer> {
    let world_id =
        crate::graphql::queries::lore::world_id_for_lore_entry(ctx, lore_entry_id).await?;
    crate::auth::viewer::viewer_for(ctx, world_id).await
}

#[derive(Default)]
pub struct LoreSecretsQuery;

#[Object]
impl LoreSecretsQuery {
    /// An entry's secrets, who each has been shown to, and the record of
    /// showing and taking back. For whoever runs the world.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_secrets(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<LoreSecrets> {
        let viewer = viewer_for_entry(ctx, lore_entry_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        lore_secrets_pg(&mut conn, &viewer, lore_entry_id).await
    }

    /// The caller's own private note on an entry; nobody else's.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn my_lore_note(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Option<LoreNote>> {
        let viewer = viewer_for_entry(ctx, lore_entry_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        my_lore_note_pg(&mut conn, viewer, lore_entry_id).await
    }
}

#[derive(Default)]
pub struct LoreSecretsMutation;

#[Object]
impl LoreSecretsMutation {
    /// Show one secret of an entry to the party, or with `toActorIds` to
    /// those characters only. Taken back with `withdrawReveal`. The Game
    /// Master's alone; never an assistant's.
    async fn reveal_lore_secret(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        secret_key: String,
        to_actor_ids: Option<Vec<Uuid>>,
    ) -> GraphQLResult<LoreSecrets> {
        authenticated_user(ctx)?;
        let viewer = viewer_for_entry(ctx, lore_entry_id).await?;
        let to = to_actor_ids.unwrap_or_default();
        let mut conn = connection(app_state(ctx)?).await?;
        reveal_lore_secret_pg(&mut conn, &viewer, lore_entry_id, &secret_key, &to).await
    }

    /// Keep, replace or (with an empty body) remove the caller's own
    /// private note on an entry.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn set_my_lore_note(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        body: String,
    ) -> GraphQLResult<Option<LoreNote>> {
        authenticated_user(ctx)?;
        let viewer = viewer_for_entry(ctx, lore_entry_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        set_my_lore_note_pg(&mut conn, viewer, lore_entry_id, &body).await
    }
}
