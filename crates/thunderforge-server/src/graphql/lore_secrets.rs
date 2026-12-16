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
use uuid::Uuid;

use crate::auth::reveals::LORE_SECRET;
use crate::auth::viewer::Viewer;
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::blocks::{Segment, segments};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused;
use crate::schema::{
    world_actors, world_lore_entries, world_lore_player_notes, world_reveal_log, world_reveals,
};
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

fn entry_world(conn: &mut PgConnection, lore_entry_id: Uuid) -> GraphQLResult<(Uuid, String)> {
    world_lore_entries::table
        .find(lore_entry_id)
        .select((world_lore_entries::world_id, world_lore_entries::content))
        .first::<(Uuid, String)>(conn)
        .optional()
        .map_err(database)?
        .ok_or_else(|| Error::new("lore entry not found"))
}

fn label_of(conn: &mut PgConnection, actor: Option<Uuid>) -> QueryResult<Option<String>> {
    match actor {
        None => Ok(None),
        Some(id) => world_actors::table
            .find(id)
            .select(world_actors::label)
            .first::<String>(conn)
            .optional(),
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
        log(conn, world_id, entry, key.as_deref(), to, "withdraw", by)?;
    }
    Ok(())
}

fn log(
    conn: &mut PgConnection,
    world_id: Uuid,
    entry: Option<Uuid>,
    key: Option<&str>,
    to: Option<Uuid>,
    action: &str,
    by: Uuid,
) -> QueryResult<()> {
    diesel::insert_into(world_reveal_log::table)
        .values((
            world_reveal_log::id.eq(Uuid::now_v7()),
            world_reveal_log::world_id.eq(world_id),
            world_reveal_log::target_kind.eq(LORE_SECRET),
            world_reveal_log::target_lore_entry_id.eq(entry),
            world_reveal_log::target_secret_key.eq(key),
            world_reveal_log::to_actor_id.eq(to),
            world_reveal_log::action.eq(action),
            world_reveal_log::by_user_id.eq(by),
        ))
        .execute(conn)?;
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
pub fn lore_secrets_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<LoreSecrets> {
    let (world_id, content) = entry_world(conn, lore_entry_id)?;
    if !viewer.runs_world(conn, world_id) {
        return Err(only_the_gm());
    }
    let rows = world_reveals::table
        .filter(world_reveals::target_kind.eq(LORE_SECRET))
        .filter(world_reveals::target_lore_entry_id.eq(lore_entry_id))
        .order((
            world_reveals::to_actor_id.is_not_null(),
            world_reveals::created_at,
        ))
        .select((
            world_reveals::id,
            world_reveals::target_secret_key,
            world_reveals::to_actor_id,
            world_reveals::created_at,
        ))
        .load::<(Uuid, Option<String>, Option<Uuid>, DateTime<Utc>)>(conn)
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
        for (id, row_key, to, at) in &rows {
            if row_key.as_deref() == Some(key.as_str()) {
                reveals.push(LoreSecretReveal {
                    id: *id,
                    to_actor_id: *to,
                    to_actor_label: label_of(conn, *to).map_err(database)?,
                    created_at: *at,
                });
            }
        }
        secrets.push(LoreSecret {
            excerpt: excerpt(&body),
            key,
            reveals,
        });
    }
    let lines = world_reveal_log::table
        .filter(world_reveal_log::target_lore_entry_id.eq(lore_entry_id))
        .order(world_reveal_log::at.desc())
        .limit(50)
        .select((
            world_reveal_log::target_secret_key,
            world_reveal_log::action,
            world_reveal_log::to_actor_id,
            world_reveal_log::at,
        ))
        .load::<(Option<String>, String, Option<Uuid>, DateTime<Utc>)>(conn)
        .map_err(database)?;
    let mut log = Vec::new();
    for (key, action, to, at) in lines {
        log.push(LoreSecretLogLine {
            secret_key: key.unwrap_or_default(),
            action,
            to_actor_label: label_of(conn, to).map_err(database)?,
            at,
        });
    }
    Ok(LoreSecrets { secrets, log })
}

/// Testable core of `revealLoreSecret`: shows the secret `key` of the
/// entry to the party (`to_actor_ids` empty) or to each character.
/// Showing what was shown changes nothing and records nothing.
pub fn reveal_lore_secret_sync(
    conn: &mut PgConnection,
    viewer: &Viewer,
    lore_entry_id: Uuid,
    key: &str,
    to_actor_ids: &[Uuid],
) -> GraphQLResult<LoreSecrets> {
    let (world_id, content) = entry_world(conn, lore_entry_id)?;
    if !viewer.runs_world(conn, world_id) {
        return Err(only_the_gm());
    }
    refuse_if_paused(conn, world_id).map_err(Error::from)?;
    if !crate::markdown::blocks::secret_keys(&content)
        .iter()
        .any(|k| k == key)
    {
        return Err(Error::new("This entry has no such secret; save it first"));
    }
    let recipients: HashSet<Uuid> = to_actor_ids.iter().copied().collect();
    if !recipients.is_empty() {
        let characters: i64 = world_actors::table
            .filter(world_actors::id.eq_any(recipients.iter().copied().collect::<Vec<_>>()))
            .filter(world_actors::world_id.eq(world_id))
            .filter(world_actors::is_npc.eq(false))
            .count()
            .get_result(conn)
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
    conn.transaction(|conn| -> QueryResult<()> {
        for to_actor in to {
            let added = diesel::insert_into(world_reveals::table)
                .values((
                    world_reveals::id.eq(Uuid::now_v7()),
                    world_reveals::world_id.eq(world_id),
                    world_reveals::target_kind.eq(LORE_SECRET),
                    world_reveals::target_lore_entry_id.eq(lore_entry_id),
                    world_reveals::target_secret_key.eq(key),
                    world_reveals::to_actor_id.eq(to_actor),
                    world_reveals::created_by.eq(viewer.user_id),
                ))
                .on_conflict_do_nothing()
                .execute(conn)?;
            if added > 0 {
                log(
                    conn,
                    world_id,
                    Some(lore_entry_id),
                    Some(key),
                    to_actor,
                    "reveal",
                    viewer.user_id,
                )?;
            }
        }
        Ok(())
    })
    .map_err(database)?;
    lore_secrets_sync(conn, viewer, lore_entry_id)
}

/// Testable core of `myLoreNote`: the caller's own note, if they may see
/// the entry.
pub fn my_lore_note_sync(
    conn: &mut PgConnection,
    viewer: Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<Option<LoreNote>> {
    if !crate::auth::lore_visibility::is_lore_visible_sync(conn, viewer, lore_entry_id)
        .map_err(database)?
    {
        return Ok(None);
    }
    world_lore_player_notes::table
        .find((lore_entry_id, viewer.user_id))
        .select((
            world_lore_player_notes::body,
            world_lore_player_notes::updated_at,
        ))
        .first::<(String, DateTime<Utc>)>(conn)
        .optional()
        .map(|row| row.map(|(body, updated_at)| LoreNote { body, updated_at }))
        .map_err(database)
}

/// Testable core of `setMyLoreNote`. An empty body removes the note.
pub fn set_my_lore_note_sync(
    conn: &mut PgConnection,
    viewer: Viewer,
    lore_entry_id: Uuid,
    body: &str,
) -> GraphQLResult<Option<LoreNote>> {
    if body.chars().count() > MAX_NOTE_CHARS {
        return Err(Error::new(format!(
            "A note holds at most {MAX_NOTE_CHARS} characters"
        )));
    }
    if !crate::auth::lore_visibility::is_lore_visible_sync(conn, viewer, lore_entry_id)
        .map_err(database)?
    {
        return Err(Error::new("lore entry not found"));
    }
    let (world_id, _) = entry_world(conn, lore_entry_id)?;
    refuse_if_paused(conn, world_id).map_err(Error::from)?;
    if body.trim().is_empty() {
        diesel::delete(world_lore_player_notes::table.find((lore_entry_id, viewer.user_id)))
            .execute(conn)
            .map_err(database)?;
        return Ok(None);
    }
    let now = Utc::now();
    diesel::insert_into(world_lore_player_notes::table)
        .values((
            world_lore_player_notes::lore_entry_id.eq(lore_entry_id),
            world_lore_player_notes::user_id.eq(viewer.user_id),
            world_lore_player_notes::body.eq(body),
            world_lore_player_notes::updated_at.eq(now),
        ))
        .on_conflict((
            world_lore_player_notes::lore_entry_id,
            world_lore_player_notes::user_id,
        ))
        .do_update()
        .set((
            world_lore_player_notes::body.eq(body),
            world_lore_player_notes::updated_at.eq(now),
        ))
        .execute(conn)
        .map_err(database)?;
    Ok(Some(LoreNote {
        body: body.to_owned(),
        updated_at: now,
    }))
}

async fn blocking<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&mut PgConnection) -> GraphQLResult<T> + Send + 'static,
) -> GraphQLResult<T> {
    let mut conn = state.db_pool.get().map_err(database)?;
    tokio::task::spawn_blocking(move || f(&mut conn))
        .await
        .map_err(|_| Error::new("Failed to spawn blocking task"))?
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
        blocking(app_state(ctx)?, move |conn| {
            lore_secrets_sync(conn, &viewer, lore_entry_id)
        })
        .await
    }

    /// The caller's own private note on an entry; nobody else's.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn my_lore_note(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Option<LoreNote>> {
        let viewer = viewer_for_entry(ctx, lore_entry_id).await?;
        blocking(app_state(ctx)?, move |conn| {
            my_lore_note_sync(conn, viewer, lore_entry_id)
        })
        .await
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
        blocking(app_state(ctx)?, move |conn| {
            reveal_lore_secret_sync(conn, &viewer, lore_entry_id, &secret_key, &to)
        })
        .await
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
        blocking(app_state(ctx)?, move |conn| {
            set_my_lore_note_sync(conn, viewer, lore_entry_id, &body)
        })
        .await
    }
}
