//! Spec 012: lore entry creation/editing/deletion/restore mutations
//! (`createLoreEntry`, `updateLoreEntry`, `deleteLoreEntry`,
//! `restoreLoreRevision`). See `specs/012-lore-wiki/contracts/lore-crud.md`,
//! `lore-revisions.md`.

use async_graphql::{Context, Error, ErrorExtensions, InputObject, Result as GraphQLResult};
use chrono::Utc;
use sqlx::Connection;
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::{LoreEntry, NewLoreRevision};
use crate::play_pause::gate::{GateError, carried_pg, refuse_if_paused_pg};
use crate::state::AppState;

/// FR-010a: fixed default for this pass — see spec.md's Clarifications
/// and Assumptions (instance-configurable quotas are explicitly deferred
/// future work, not built here).
pub const MAX_LORE_CONTENT_BYTES: usize = 25 * 1024 * 1024;

#[derive(InputObject, Debug, Clone)]
pub struct CreateLoreEntryInput {
    pub world_id: Uuid,
    pub title: String,
    pub content: Option<String>,
    /// Spec 105 (R4): created hidden, a draft only the Game Master sees.
    /// Defaults to false.
    pub hidden: Option<bool>,
}

#[derive(InputObject, Debug, Clone)]
pub struct UpdateLoreEntryInput {
    pub lore_entry_id: Uuid,
    pub title: Option<String>,
    pub content: Option<String>,
    /// REQUIRED whenever `content` is provided (FR-019) — the revision
    /// the author was editing against, compared to the entry's actual
    /// `current_revision_id` at write time to detect a conflicting
    /// concurrent save.
    pub expected_current_revision_id: Option<Uuid>,
}

#[derive(Debug, thiserror::Error)]
pub enum LoreWriteError {
    #[error("database error: {0}")]
    Database(String),
    #[error("lore entry not found")]
    NotFound,
    #[error("lore entry content exceeds the 25 MB limit")]
    TooLarge,
    #[error("someone else saved this entry first; reload the current content and try again")]
    Conflict,
    #[error("play paused")]
    Paused(GateError),
}

impl From<sqlx::Error> for LoreWriteError {
    fn from(e: sqlx::Error) -> Self {
        match carried_pg(&e) {
            Some(refused) => LoreWriteError::Paused(refused),
            None => LoreWriteError::Database(e.to_string()),
        }
    }
}

pub(crate) fn to_graphql_error(e: LoreWriteError) -> Error {
    let msg = e.to_string();
    match e {
        LoreWriteError::Paused(refused) => refused.into(),
        LoreWriteError::Conflict => {
            Error::new(msg).extend_with(|_, ext| ext.set("code", "CONFLICT"))
        }
        LoreWriteError::NotFound => {
            Error::new(msg).extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
        }
        _ => Error::new(msg),
    }
}

/// One lore entry, every column, through sqlx. `None` when it is not there.
pub(crate) async fn load_lore_entry_pg(
    conn: &mut sqlx::PgConnection,
    entry_id: Uuid,
) -> Result<Option<LoreEntry>, sqlx::Error> {
    sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE id = $1",
        entry_id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// Appends one revision row.
async fn insert_revision(
    conn: &mut sqlx::PgConnection,
    revision: NewLoreRevision,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_lore_revisions
             (id, lore_entry_id, content_markdown, author_id, restored_from_revision_id,
              created_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
        revision.id,
        revision.lore_entry_id,
        revision.content_markdown,
        revision.author_id,
        revision.restored_from_revision_id,
        revision.created_at,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Testable core of `LoreMutation::create_lore_entry`. DM-only (FR-002).
pub async fn create_lore_entry_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: CreateLoreEntryInput,
) -> Result<LoreEntry, LoreWriteError> {
    if !is_dm_of_world(state, user_id, is_admin, input.world_id)
        .await
        .map_err(|e| LoreWriteError::Database(e.message))?
    {
        return Err(LoreWriteError::Database(
            "Only the DM (Owner or GM) may create lore entries".to_string(),
        ));
    }

    let content =
        crate::markdown::blocks::assign_secret_keys(&input.content.clone().unwrap_or_default());
    if content.len() > MAX_LORE_CONTENT_BYTES {
        return Err(LoreWriteError::TooLarge);
    }

    let world_id = input.world_id;
    let title = input.title.clone();
    let hidden = input.hidden.unwrap_or(false);
    let mut conn = crate::db::acquire(&state.pg).await?;

    let mut tx = conn.begin().await?;
    refuse_if_paused_pg(&mut tx, world_id)
        .await
        .map_err(LoreWriteError::Paused)?;
    let slug =
        crate::markdown::slug::unique_slug_for_world_pg(&mut tx, world_id, &title, None).await?;
    let entry_id = Uuid::now_v7();
    let now = Utc::now().naive_utc();

    sqlx::query!(
        "INSERT INTO world_lore_entries
             (id, world_id, title, slug, content, hidden, created_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        entry_id,
        world_id,
        title,
        slug,
        content,
        hidden,
        user_id,
        now,
        now,
    )
    .execute(&mut *tx)
    .await?;
    // Spec 113 (R2): linked as it is written, inside this transaction; after
    // the entry exists, so its own title counts as a name it holds.
    let (content, auto_linked) =
        crate::graphql::lore_autolink::apply_pg(&mut tx, world_id, entry_id, &content).await?;

    if !content.is_empty() {
        let revision_id = Uuid::now_v7();
        insert_revision(
            &mut tx,
            NewLoreRevision {
                id: revision_id,
                lore_entry_id: entry_id,
                content_markdown: content.clone(),
                author_id: user_id,
                restored_from_revision_id: None,
                created_at: now,
            },
        )
        .await?;

        sqlx::query!(
            "UPDATE world_lore_entries SET current_revision_id = $1, content = $3 WHERE id = $2",
            revision_id,
            entry_id,
            content,
        )
        .execute(&mut *tx)
        .await?;

        // Spec 105 (FR-023a): resolved in the writer's view.
        let writer = crate::markdown::links::LinkReader::for_viewer_pg(
            &mut tx,
            crate::auth::viewer::Viewer::caller(user_id, is_admin),
            world_id,
        )
        .await?;
        crate::markdown::links::reindex_lore_entry_pg(
            &mut tx, world_id, entry_id, &content, &writer,
        )
        .await?;
        crate::graphql::lore_autolink::record_pg(
            &mut tx,
            entry_id,
            revision_id,
            &auto_linked,
            user_id,
        )
        .await?;
    }

    let entry = load_lore_entry_pg(&mut tx, entry_id)
        .await?
        .ok_or(LoreWriteError::NotFound)?;
    tx.commit().await?;
    crate::lore_events::announce_entry_pg(&mut conn, entry_id, user_id).await;
    Ok(entry)
}

/// Testable core of `LoreMutation::update_lore_entry`. Editor/Owner
/// permission (FR-003); regenerates slug on title change (FR-014);
/// enforces the 25 MB content cap (FR-010a) and optimistic-concurrency
/// conflict detection (FR-019) before any row is written.
pub async fn update_lore_entry_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: UpdateLoreEntryInput,
) -> Result<LoreEntry, LoreWriteError> {
    update_lore_entry_linking(state, user_id, is_admin, input, true).await
}

/// [`update_lore_entry_impl`], choosing whether the save links names as it
/// is written (spec 113). Accepting proposals saves without, so it links
/// only what was accepted.
pub async fn update_lore_entry_linking(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: UpdateLoreEntryInput,
    auto_link: bool,
) -> Result<LoreEntry, LoreWriteError> {
    require_lore_permission(
        state,
        user_id,
        is_admin,
        input.lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await
    .map_err(|e| LoreWriteError::Database(e.message))?;

    if let Some(content) = &input.content
        && content.len() > MAX_LORE_CONTENT_BYTES
    {
        return Err(LoreWriteError::TooLarge);
    }

    let entry_id = input.lore_entry_id;
    let mut conn = crate::db::acquire(&state.pg).await?;

    let mut tx = conn.begin().await?;
    let existing = load_lore_entry_pg(&mut tx, entry_id)
        .await?
        .ok_or(LoreWriteError::NotFound)?;
    refuse_if_paused_pg(&mut tx, existing.world_id)
        .await
        .map_err(LoreWriteError::Paused)?;

    let now = Utc::now().naive_utc();
    let new_title = input
        .title
        .clone()
        .unwrap_or_else(|| existing.title.clone());
    let new_slug = if let Some(title) = &input.title
        && title != &existing.title
    {
        crate::markdown::slug::unique_slug_for_world_pg(
            &mut tx,
            existing.world_id,
            title,
            Some(entry_id),
        )
        .await?
    } else {
        existing.slug.clone()
    };

    let mut current_revision_id = existing.current_revision_id;
    let mut new_content = existing.content.clone();

    if let Some(content) = &input.content {
        if existing.current_revision_id != input.expected_current_revision_id {
            return Err(LoreWriteError::Conflict);
        }
        // Spec 108 (R2): secrets get their keys, and a writer who
        // could not see a secret cannot delete it by saving.
        let sight = crate::graphql::lore_reader::SecretSight::for_viewer_pg(
            &mut tx,
            &crate::auth::viewer::Viewer::caller(user_id, is_admin),
            existing.world_id,
        )
        .await;
        let content = &crate::markdown::blocks::keep_unseen_secrets(
            &existing.content,
            &crate::markdown::blocks::assign_secret_keys(content),
            |key| sight.sees(entry_id, key),
        );
        // Spec 113 (R2): linked as it is written, inside this transaction.
        let (content, auto_linked) = if auto_link {
            crate::graphql::lore_autolink::apply_pg(&mut tx, existing.world_id, entry_id, content)
                .await?
        } else {
            (content.clone(), Vec::new())
        };
        let content = &content;

        let revision_id = Uuid::now_v7();
        insert_revision(
            &mut tx,
            NewLoreRevision {
                id: revision_id,
                lore_entry_id: entry_id,
                content_markdown: content.clone(),
                author_id: user_id,
                restored_from_revision_id: None,
                created_at: now,
            },
        )
        .await?;

        let writer = crate::markdown::links::LinkReader::for_viewer_pg(
            &mut tx,
            crate::auth::viewer::Viewer::caller(user_id, is_admin),
            existing.world_id,
        )
        .await?;
        crate::markdown::links::reindex_lore_entry_pg(
            &mut tx,
            existing.world_id,
            entry_id,
            content,
            &writer,
        )
        .await?;
        crate::graphql::lore_autolink::prune_pg(&mut tx, entry_id).await?;
        crate::graphql::lore_autolink::record_pg(
            &mut tx,
            entry_id,
            revision_id,
            &auto_linked,
            user_id,
        )
        .await?;

        current_revision_id = Some(revision_id);
        new_content = content.clone();
    }

    sqlx::query!(
        "UPDATE world_lore_entries
         SET title = $1, slug = $2, content = $3, current_revision_id = $4, updated_at = $5
         WHERE id = $6",
        new_title,
        new_slug,
        new_content,
        current_revision_id,
        now,
        entry_id,
    )
    .execute(&mut *tx)
    .await?;

    let entry = load_lore_entry_pg(&mut tx, entry_id)
        .await?
        .ok_or(LoreWriteError::NotFound)?;
    tx.commit().await?;
    crate::lore_events::announce_entry_pg(&mut conn, entry_id, user_id).await;
    Ok(entry)
}

/// Testable core of `LoreMutation::delete_lore_entry`. Owner-level
/// permission (FR-021, entry-level Owner per spec Clarifications, not
/// DM-only). Cascades (revisions/permissions/images/tags/outgoing links)
/// and nulling out other entries'/actors' incoming links are both handled
/// by the migrations' `ON DELETE` actions — no application-level cleanup
/// needed (FR-020).
///
/// Spec 031 (FR-038) adds the one thing the database cannot decide: where
/// the children go. The column's `ON DELETE SET NULL` would flatten them to
/// the top level, which loses information nobody asked to lose — the
/// deleted entry's own parent is still a true, more specific home. So the
/// children are handed to their grandparent first, in the same transaction
/// as the delete, and the `SET NULL` stays behind as the backstop for the
/// case where this path is bypassed. A deleted root has no grandparent, and
/// its children becoming roots is then the correct answer rather than a
/// fallback.
pub async fn delete_lore_entry_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    lore_entry_id: Uuid,
) -> Result<bool, LoreWriteError> {
    require_lore_permission(
        state,
        user_id,
        is_admin,
        lore_entry_id,
        ActorPermissionLevel::Owner,
    )
    .await
    .map_err(|e| LoreWriteError::Database(e.message))?;

    let mut conn = crate::db::acquire(&state.pg).await?;

    let mut tx = conn.begin().await?;
    let existing = sqlx::query!(
        "SELECT world_id, parent_id, hidden FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(existing) = existing else {
        return Ok(false);
    };
    refuse_if_paused_pg(&mut tx, existing.world_id)
        .await
        .map_err(LoreWriteError::Paused)?;

    // The same lock a move takes, so a move that would have parented
    // something under this entry either lands before the children are
    // gathered or finds the entry already gone. Without it a child
    // could arrive between the re-parent and the delete, and only the
    // database's SET NULL backstop would catch it — correct, but it
    // would flatten a subtree the tree still had a home for.
    crate::graphql::mutations_lore_tree::lock_world_tree(&mut tx, existing.world_id).await?;

    sqlx::query!(
        "UPDATE world_lore_entries SET parent_id = $1 WHERE parent_id = $2",
        existing.parent_id,
        lore_entry_id,
    )
    .execute(&mut *tx)
    .await?;

    let deleted = sqlx::query!(
        "DELETE FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    if deleted > 0 {
        crate::lore_events::announce_lore_changed_pg(
            &mut conn,
            existing.world_id,
            crate::lore_events::LoreChange::Entry {
                id: lore_entry_id,
                gm_only: existing.hidden,
            },
            user_id,
        )
        .await;
    }

    Ok(deleted > 0)
}

/// Testable core of `LoreMutation::restore_lore_revision`. Editor/Owner
/// on the revision's parent entry (FR-018); appends a new revision
/// recording the restore rather than deleting/mutating any existing one.
pub async fn restore_lore_revision_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    revision_id: Uuid,
) -> Result<LoreEntry, LoreWriteError> {
    let lore_entry_id = sqlx::query_scalar!(
        "SELECT lore_entry_id FROM world_lore_revisions WHERE id = $1",
        revision_id
    )
    .fetch_optional(&state.pg)
    .await?
    .ok_or(LoreWriteError::NotFound)?;

    require_lore_permission(
        state,
        user_id,
        is_admin,
        lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await
    .map_err(|e| LoreWriteError::Database(e.message))?;

    let mut conn = crate::db::acquire(&state.pg).await?;

    let mut tx = conn.begin().await?;
    let target = sqlx::query_as!(
        crate::models::LoreRevision,
        "SELECT id, lore_entry_id, content_markdown, author_id, restored_from_revision_id,
                created_at
         FROM world_lore_revisions WHERE id = $1",
        revision_id
    )
    .fetch_one(&mut *tx)
    .await?;

    let entry = load_lore_entry_pg(&mut tx, lore_entry_id)
        .await?
        .ok_or_else(|| LoreWriteError::from(sqlx::Error::RowNotFound))?;
    refuse_if_paused_pg(&mut tx, entry.world_id)
        .await
        .map_err(LoreWriteError::Paused)?;

    let now = Utc::now().naive_utc();
    let new_revision_id = Uuid::now_v7();
    insert_revision(
        &mut tx,
        NewLoreRevision {
            id: new_revision_id,
            lore_entry_id,
            content_markdown: target.content_markdown.clone(),
            author_id: user_id,
            restored_from_revision_id: Some(target.id),
            created_at: now,
        },
    )
    .await?;

    let writer = crate::markdown::links::LinkReader::for_viewer_pg(
        &mut tx,
        crate::auth::viewer::Viewer::caller(user_id, is_admin),
        entry.world_id,
    )
    .await?;
    crate::markdown::links::reindex_lore_entry_pg(
        &mut tx,
        entry.world_id,
        lore_entry_id,
        &target.content_markdown,
        &writer,
    )
    .await?;
    // Spec 113: a restore brings back the old words as they were, unlinked
    // again; links it no longer makes are no longer automatic ones.
    crate::graphql::lore_autolink::prune_pg(&mut tx, lore_entry_id).await?;

    sqlx::query!(
        "UPDATE world_lore_entries
         SET content = $1, current_revision_id = $2, updated_at = $3
         WHERE id = $4",
        target.content_markdown,
        new_revision_id,
        now,
        lore_entry_id,
    )
    .execute(&mut *tx)
    .await?;

    let entry = load_lore_entry_pg(&mut tx, lore_entry_id)
        .await?
        .ok_or_else(|| LoreWriteError::from(sqlx::Error::RowNotFound))?;
    tx.commit().await?;
    crate::lore_events::announce_entry_pg(&mut conn, lore_entry_id, user_id).await;
    Ok(entry)
}

#[derive(Default)]
pub struct LoreMutation;

#[async_graphql::Object]
impl LoreMutation {
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn create_lore_entry(
        &self,
        ctx: &Context<'_>,
        input: CreateLoreEntryInput,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        create_lore_entry_impl(state, auth_user.user_id, auth_user.is_admin, input)
            .await
            .map(GraphQLLoreEntry::from)
            .map_err(to_graphql_error)
    }

    /// Spec 105 (R4): hide an entry from players, or show it again. The Game
    /// Master's alone; to anyone else the entry reads as missing.
    async fn set_lore_entry_hidden(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        hidden: bool,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        crate::graphql::lore_destination::set_lore_entry_hidden_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            lore_entry_id,
            hidden,
        )
        .await
        .map(GraphQLLoreEntry::from)
    }

    /// Rename a lore entry, or replace its whole text (pass the
    /// `currentRevisionId` you read it at as `expectedCurrentRevisionId`).
    /// To change part of the text, quote it with `editLoreEntry` instead.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn update_lore_entry(
        &self,
        ctx: &Context<'_>,
        input: UpdateLoreEntryInput,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        update_lore_entry_impl(state, auth_user.user_id, auth_user.is_admin, input)
            .await
            .map(GraphQLLoreEntry::from)
            .map_err(to_graphql_error)
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_lore_entry(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        delete_lore_entry_impl(state, auth_user.user_id, auth_user.is_admin, lore_entry_id)
            .await
            .map_err(to_graphql_error)
    }

    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn restore_lore_revision(
        &self,
        ctx: &Context<'_>,
        revision_id: Uuid,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        restore_lore_revision_impl(state, auth_user.user_id, auth_user.is_admin, revision_id)
            .await
            .map(GraphQLLoreEntry::from)
            .map_err(to_graphql_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{
        insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    /// FR-002: only the DM may create a lore entry; FR-012/FR-013: slug
    /// is derived from the title.
    #[tokio::test]
    async fn dm_can_create_lore_entry_with_derived_slug() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Ancient Ruins of Veldrath".to_string(),
                content: None,
                hidden: None,
            },
        )
        .await
        .expect("DM should be able to create a lore entry");

        assert_eq!(entry.title, "Ancient Ruins of Veldrath");
        assert_eq!(entry.slug, "ancient-ruins-of-veldrath");
        assert!(
            entry.current_revision_id.is_none(),
            "empty initial content creates no revision"
        );
    }

    /// FR-002: a non-DM caller is rejected.
    #[tokio::test]
    async fn non_dm_cannot_create_lore_entry() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let result = create_lore_entry_impl(
            &state,
            player_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Should not exist".to_string(),
                content: None,
                hidden: None,
            },
        )
        .await;
        assert!(
            result.is_err(),
            "a Player-role caller must not be able to create lore entries"
        );
    }

    /// FR-016: a content-bearing update appends a revision and updates
    /// `current_revision_id`.
    #[tokio::test]
    async fn update_with_content_appends_revision() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Entry".to_string(),
                content: None,
                hidden: None,
            },
        )
        .await
        .unwrap();
        assert!(entry.current_revision_id.is_none());

        let updated = update_lore_entry_impl(
            &state,
            owner_id,
            false,
            UpdateLoreEntryInput {
                lore_entry_id: entry.id,
                title: None,
                content: Some("Hello world".to_string()),
                expected_current_revision_id: None,
            },
        )
        .await
        .expect("first content save should succeed (expected=None matches entry's None)");
        assert!(updated.current_revision_id.is_some());
        assert_eq!(updated.content, "Hello world");
    }

    /// FR-019: a save whose `expectedCurrentRevisionId` no longer matches
    /// the entry's actual latest revision is rejected outright with a
    /// conflict — never silently overwritten.
    #[tokio::test]
    async fn concurrent_conflicting_save_is_rejected() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Entry".to_string(),
                content: Some("v1".to_string()),
                hidden: None,
            },
        )
        .await
        .unwrap();
        let v1_revision = entry.current_revision_id;

        // First author saves successfully against v1.
        let v2 = update_lore_entry_impl(
            &state,
            owner_id,
            false,
            UpdateLoreEntryInput {
                lore_entry_id: entry.id,
                title: None,
                content: Some("v2".to_string()),
                expected_current_revision_id: v1_revision,
            },
        )
        .await
        .expect("first save against the correct expected revision should succeed");
        assert_eq!(v2.content, "v2");

        // Second author, still holding the stale v1 revision id, is rejected.
        let conflict = update_lore_entry_impl(
            &state,
            owner_id,
            false,
            UpdateLoreEntryInput {
                lore_entry_id: entry.id,
                title: None,
                content: Some("conflicting v2".to_string()),
                expected_current_revision_id: v1_revision,
            },
        )
        .await;
        assert!(matches!(conflict, Err(LoreWriteError::Conflict)));

        // The rejected save must not have overwritten anything.
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let reloaded = load_lore_entry_pg(&mut conn, entry.id)
            .await
            .unwrap()
            .expect("entry");
        assert_eq!(
            reloaded.content, "v2",
            "the rejected conflicting save must not appear"
        );
    }

    /// FR-021: entry-level Owner (not DM-only) can delete; Editor cannot.
    #[tokio::test]
    async fn owner_level_can_delete_but_editor_cannot() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Entry".to_string(),
                content: None,
                hidden: None,
            },
        )
        .await
        .unwrap();

        let mut db = test_db();
        let editor_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, editor_id, "Player");
        sqlx::query!(
            "INSERT INTO world_lore_permissions (id, lore_entry_id, world_member_user_id, level)
             VALUES ($1, $2, $3, $4)",
            Uuid::now_v7(),
            entry.id,
            editor_id,
            "Editor",
        )
        .execute(&state.pg)
        .await
        .unwrap();

        let denied = delete_lore_entry_impl(&state, editor_id, false, entry.id).await;
        assert!(
            denied.is_err(),
            "an Editor-level (not Owner-level) member must not be able to delete"
        );

        let allowed = delete_lore_entry_impl(&state, owner_id, false, entry.id).await;
        assert!(
            allowed.is_ok(),
            "the DM (implicit Owner) should be able to delete"
        );
    }

    /// FR-018: restoring a prior revision appends a new revision (never
    /// deletes history) and updates the entry's current content.
    #[tokio::test]
    async fn restore_appends_new_revision_without_deleting_history() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);

        let entry = create_lore_entry_impl(
            &state,
            owner_id,
            false,
            CreateLoreEntryInput {
                world_id,
                title: "Entry".to_string(),
                content: Some("v1".to_string()),
                hidden: None,
            },
        )
        .await
        .unwrap();
        let v1_revision = entry.current_revision_id.unwrap();

        let v2 = update_lore_entry_impl(
            &state,
            owner_id,
            false,
            UpdateLoreEntryInput {
                lore_entry_id: entry.id,
                title: None,
                content: Some("v2".to_string()),
                expected_current_revision_id: Some(v1_revision),
            },
        )
        .await
        .unwrap();
        assert_eq!(v2.content, "v2");

        let restored = restore_lore_revision_impl(&state, owner_id, false, v1_revision)
            .await
            .expect("restoring an earlier revision should succeed");
        assert_eq!(restored.content, "v1");

        let revision_count = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_lore_revisions WHERE lore_entry_id = $1"#,
            entry.id
        )
        .fetch_one(&state.pg)
        .await
        .unwrap();
        assert_eq!(
            revision_count, 3,
            "v1, v2, and the restore-as-v3 must all remain in history"
        );
    }
}
