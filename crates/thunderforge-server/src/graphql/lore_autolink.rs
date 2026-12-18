//! Spec 113 US1: lore links itself as it is written.
//!
//! On every save, inside the save's transaction (research R2), the first
//! unlinked mention of each other entry's title or alias becomes a
//! `[[link]]`, so the links are part of the revision the author made. Hidden
//! entries are never linked to (FR-004), nor names two entries share or
//! names under three characters (FR-003), nor a pair someone undid (FR-005).
//! Each link a save made is remembered (research R3), so the editor can
//! mark it and offer to undo it.

use async_graphql::{
    Context, Error, ErrorExtensions, Object, Result as GraphQLResult, SimpleObject,
};
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::viewer::Viewer;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::lore_events::{LoreChange, announce_lore_changed_pg};
use crate::markdown::mentions::{first_mentions, link_ranges, linked_titles};
use crate::mcp::directive::mcp;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// One link a save made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoLinkMade {
    pub target: Uuid,
    pub words: String,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreAutoLink {
    pub target: GraphQLLoreEntry,
    pub words: String,
    /// True when the entry's current revision made this link: the editor's
    /// "Linked N names" count.
    pub made_in_current_revision: bool,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

fn not_found() -> Error {
    Error::new("lore entry not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

/// Whether the world links lore as it is written (FR-001). On unless the
/// Game Master turned it off.
pub async fn auto_link_on_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_scalar!("SELECT lore_auto_link FROM worlds WHERE id = $1", world_id)
            .fetch_optional(&mut *conn)
            .await?
            .unwrap_or(false),
    )
}

/// The entries `source_id` may be linked to, each with its names: every
/// entry of the world but the source and hidden ones, and pairs the source
/// refuses; names another entry also uses are left out (FR-003, FR-004).
/// Short names are left to [`first_mentions`]. One query.
pub async fn eligible_targets_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    source_id: Uuid,
) -> Result<Vec<(Uuid, Vec<String>)>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"WITH names AS (
               SELECT e.id, e.hidden, e.title AS name
               FROM world_lore_entries e WHERE e.world_id = $1
               UNION ALL
               SELECT a.lore_entry_id, e.hidden, a.alias
               FROM world_lore_aliases a
               JOIN world_lore_entries e ON e.id = a.lore_entry_id
               WHERE a.world_id = $1
           ),
           shared AS (
               SELECT lower(btrim(name)) AS key FROM names
               GROUP BY 1 HAVING count(DISTINCT id) > 1
           )
           SELECT n.id AS "id!", n.name AS "name!"
           FROM names n
           WHERE n.id <> $2
             AND NOT n.hidden
             AND lower(btrim(n.name)) NOT IN (SELECT key FROM shared)
             AND NOT EXISTS (
                 SELECT 1 FROM world_lore_link_refusals r
                 WHERE r.source_lore_entry_id = $2 AND r.target_lore_entry_id = n.id
             )
           ORDER BY n.id"#,
        world_id,
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut targets: Vec<(Uuid, Vec<String>)> = Vec::new();
    for row in rows {
        match targets.last_mut() {
            Some((id, names)) if *id == row.id => names.push(row.name),
            _ => targets.push((row.id, vec![row.name])),
        }
    }
    Ok(targets)
}

/// `targets` without those `text` already links to by any of their names.
pub fn not_yet_linked(text: &str, targets: Vec<(Uuid, Vec<String>)>) -> Vec<(Uuid, Vec<String>)> {
    let linked: std::collections::HashSet<String> = linked_titles(text)
        .into_iter()
        .map(|t| t.trim().to_lowercase())
        .collect();
    targets
        .into_iter()
        .filter(|(_, names)| {
            !names
                .iter()
                .any(|n| linked.contains(&n.trim().to_lowercase()))
        })
        .collect()
}

/// The links `text` would gain, and the text with them: the first unlinked
/// mention of each target, in the author's words (research R2).
pub fn link_text(text: &str, targets: &[(Uuid, Vec<String>)]) -> (String, Vec<AutoLinkMade>) {
    let found = first_mentions(text, targets);
    if found.is_empty() {
        return (text.to_owned(), Vec::new());
    }
    let made = found
        .iter()
        .map(|(id, (start, end))| AutoLinkMade {
            target: *id,
            words: text[*start..*end].to_owned(),
        })
        .collect();
    let ranges: Vec<(usize, usize)> = found.iter().map(|(_, r)| *r).collect();
    (link_ranges(text, &ranges), made)
}

/// Link `content`, about to be saved as `source_id`'s text, when the world
/// links as it is written. Returns the text to save and the links made. A
/// text that linking would take over the size limit saves as written.
pub async fn apply_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    source_id: Uuid,
    content: &str,
) -> Result<(String, Vec<AutoLinkMade>), sqlx::Error> {
    if content.is_empty() || !auto_link_on_pg(conn, world_id).await? {
        return Ok((content.to_owned(), Vec::new()));
    }
    let targets = not_yet_linked(
        content,
        eligible_targets_pg(conn, world_id, source_id).await?,
    );
    let (linked, made) = link_text(content, &targets);
    if linked.len() > crate::graphql::mutations_lore::MAX_LORE_CONTENT_BYTES {
        return Ok((content.to_owned(), Vec::new()));
    }
    Ok((linked, made))
}

/// Remember the links `revision_id` made (research R3).
pub async fn record_pg(
    conn: &mut sqlx::PgConnection,
    entry_id: Uuid,
    revision_id: Uuid,
    made: &[AutoLinkMade],
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now();
    for link in made {
        sqlx::query!(
            "INSERT INTO world_lore_auto_links
                 (lore_entry_id, target_lore_entry_id, words, revision_id, created_by, created_at)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (lore_entry_id, target_lore_entry_id)
             DO UPDATE SET words = EXCLUDED.words, revision_id = EXCLUDED.revision_id,
                           created_by = EXCLUDED.created_by, created_at = EXCLUDED.created_at",
            entry_id,
            link.target,
            link.words,
            revision_id,
            user_id,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Forget the links of `entry_id` its text no longer makes: run after the
/// link rebuild, which holds what the text links now.
pub async fn prune_pg(conn: &mut sqlx::PgConnection, entry_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM world_lore_auto_links a
         WHERE a.lore_entry_id = $1
           AND NOT EXISTS (
               SELECT 1 FROM world_lore_links l
               WHERE l.source_lore_entry_id = $1
                 AND l.target_lore_entry_id = a.target_lore_entry_id
           )",
        entry_id
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Reads and writes.

/// Testable core of `loreAutoLinks`: the links saves made in the entry's
/// current text, for its editors; a reader who may see the entry but not
/// edit it is told nothing (empty), and one who may not see it is told it
/// is not there, as every other read of an entry.
pub async fn lore_auto_links_impl(
    state: &AppState,
    viewer: Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<Vec<LoreAutoLink>> {
    {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        if !crate::auth::lore_visibility::is_lore_visible_pg(&mut conn, viewer, lore_entry_id)
            .await
            .map_err(database)?
        {
            return Err(Error::new("lore entry not found"));
        }
    }
    if require_lore_permission(
        state,
        viewer.user_id,
        viewer.is_admin,
        lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await
    .is_err()
    {
        return Ok(Vec::new());
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let rows = sqlx::query!(
        r#"SELECT a.target_lore_entry_id, a.words,
                  (a.revision_id = e.current_revision_id) AS "current!"
           FROM world_lore_auto_links a
           JOIN world_lore_entries e ON e.id = a.lore_entry_id
           WHERE a.lore_entry_id = $1
           ORDER BY a.created_at, a.words"#,
        lore_entry_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.target_lore_entry_id).collect();
    let entries = crate::graphql::queries::lore::lore_entries_by_ids(&mut conn, &ids)
        .await
        .map_err(database)?;
    let Some(world_id) = entries.first().map(|e| e.world_id) else {
        return Ok(Vec::new());
    };
    let entries = crate::auth::lore_visibility::retain_visible_pg(
        &mut conn,
        viewer,
        world_id,
        entries,
        |e| crate::auth::lore_visibility::LoreVisibility {
            id: e.id,
            hidden: e.hidden,
        },
    )
    .await
    .map_err(database)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let target = entries
                .iter()
                .find(|e| e.id == row.target_lore_entry_id)?
                .clone();
            Some(LoreAutoLink {
                target: GraphQLLoreEntry::from(target),
                words: row.words,
                made_in_current_revision: row.current,
            })
        })
        .collect())
}

/// Testable core of `setLoreAutoLink`: whoever runs the world turns linking
/// as it is written on or off (FR-001).
pub async fn set_lore_auto_link_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    on: bool,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    if !viewer.runs_world_pg(&mut conn, world_id).await {
        return Err(Error::new("Only whoever runs the world changes this")
            .extend_with(|_, ext| ext.set("code", "FORBIDDEN")));
    }
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(Error::from)?;
    sqlx::query!(
        "UPDATE worlds SET lore_auto_link = $2 WHERE id = $1",
        world_id,
        on
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    announce_lore_changed_pg(
        &mut conn,
        world_id,
        LoreChange::World { gm_only: true },
        viewer.user_id,
    )
    .await;
    Ok(on)
}

/// Testable core of `undoLoreAutoLink`: the link back to plain words, as a
/// revision of the entry (spec 012's conflict rule), and never made again
/// for this pair (FR-005).
pub async fn undo_lore_auto_link_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_entry_id: Uuid,
    target_entry_id: Uuid,
    expected_current_revision_id: Option<Uuid>,
) -> GraphQLResult<crate::models::LoreEntry> {
    use crate::graphql::mutations_lore::{
        LoreWriteError, UpdateLoreEntryInput, load_lore_entry_pg, to_graphql_error,
        update_lore_entry_impl,
    };
    require_lore_permission(
        state,
        user_id,
        is_admin,
        lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    let (entry, names) = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let entry = load_lore_entry_pg(&mut conn, lore_entry_id)
            .await
            .map_err(database)?
            .ok_or_else(not_found)?;
        refuse_if_paused_pg(&mut conn, entry.world_id)
            .await
            .map_err(Error::from)?;
        if entry.current_revision_id != expected_current_revision_id {
            return Err(to_graphql_error(LoreWriteError::Conflict));
        }
        let names: Vec<String> = sqlx::query_scalar!(
            r#"SELECT title AS "name!" FROM world_lore_entries
               WHERE id = $1 AND world_id = $2
               UNION ALL
               SELECT alias FROM world_lore_aliases WHERE lore_entry_id = $1"#,
            target_entry_id,
            entry.world_id,
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(database)?;
        if names.is_empty() {
            return Err(not_found());
        }
        sqlx::query!(
            "INSERT INTO world_lore_link_refusals
                 (source_lore_entry_id, target_lore_entry_id, created_by, created_at)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
            lore_entry_id,
            target_entry_id,
            user_id,
            chrono::Utc::now(),
        )
        .execute(&mut *conn)
        .await
        .map_err(database)?;
        (entry, names)
    };
    let Some(content) = crate::markdown::mentions::unlink_first(&entry.content, &names) else {
        // The link is already gone; the refusal is what was asked for.
        return Ok(entry);
    };
    update_lore_entry_impl(
        state,
        user_id,
        is_admin,
        UpdateLoreEntryInput {
            lore_entry_id,
            title: None,
            content: Some(content),
            expected_current_revision_id,
        },
    )
    .await
    .map_err(to_graphql_error)
}

#[derive(Default)]
pub struct LoreAutoLinkQuery;

#[Object]
impl LoreAutoLinkQuery {
    /// Whether this world links lore as it is written (FR-001). On by default.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_auto_link(&self, ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<bool> {
        let user = authenticated_user(ctx)?;
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        crate::auth::world_membership::require_world_member_pg(&mut conn, user.user_id, world_id)
            .await
            .map_err(|_| Error::new("world not found"))?;
        auto_link_on_pg(&mut conn, world_id).await.map_err(database)
    }

    /// The links saves made in this entry's current text, for its editors
    /// (FR-006); empty for anyone else.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_auto_links(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Vec<LoreAutoLink>> {
        let world_id =
            crate::graphql::queries::lore::world_id_for_lore_entry(ctx, lore_entry_id).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        lore_auto_links_impl(app_state(ctx)?, viewer, lore_entry_id).await
    }
}

#[derive(Default)]
pub struct LoreAutoLinkMutation;

#[Object]
impl LoreAutoLinkMutation {
    /// Turn linking as you write on or off for the world. Whoever runs it.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn set_lore_auto_link(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        on: bool,
    ) -> GraphQLResult<bool> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        set_lore_auto_link_impl(app_state(ctx)?, viewer, world_id, on).await
    }

    /// Undo one automatic link: its words stay, the link goes, and this
    /// entry is never linked to that one automatically again.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn undo_lore_auto_link(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        target_entry_id: Uuid,
        expected_current_revision_id: Option<Uuid>,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let user = authenticated_user(ctx)?;
        undo_lore_auto_link_impl(
            app_state(ctx)?,
            user.user_id,
            user.is_admin,
            lore_entry_id,
            target_entry_id,
            expected_current_revision_id,
        )
        .await
        .map(GraphQLLoreEntry::from)
    }
}

#[cfg(test)]
#[path = "lore_autolink_tests.rs"]
mod tests;
