//! Spec 117 US3 and US7: an assistant edits a lore entry by quoting the
//! text to change, instead of sending the whole body back, and may try the
//! edit first (`dryRun`).
//!
//! # Why the tool sets no `writes` (research R5)
//!
//! The executor tags an entry as AI-assisted after any write tool whose
//! `writes` names a kind. A dry run writes nothing and must leave no mark,
//! so `editLoreEntry` sets no `writes` (it is in `WRITES_UNTAGGED`) and the
//! resolver records the assistant write itself, only when it saved.
//!
//! # One save path
//!
//! The replaced text goes through `update_lore_entry_impl`, the ordinary
//! save: permission, pause, the revision check, secret keys and the secrets
//! the writer cannot see, auto-linking, one revision, the link index and
//! the world event. The checks before it are the same ones, made early so
//! a dry run is refused exactly as the save would be.

use async_graphql::{Context, Error, InputObject, Object, Result as GraphQLResult, SimpleObject};
use chrono::NaiveDateTime;
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::viewer::Viewer;
use crate::graphql::lore_assistant::refused;
use crate::graphql::lore_assistant_text::{added_links, apply_replacements, unified_diff};
use crate::graphql::lore_reader::SecretSight;
use crate::graphql::mutations_lore::{
    UpdateLoreEntryInput, load_lore_entry_pg, to_graphql_error, update_lore_entry_impl,
};
use crate::graphql::types::ActorPermissionLevel;
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::links::{LinkReader, LinkTarget, resolve_title_pg};
use crate::mcp::directive::mcp;
use crate::state::AppState;

/// One exact replacement.
#[derive(InputObject, Debug, Clone)]
pub struct LoreReplacementInput {
    /// Text that occurs exactly once in the entry (as you read it), at the
    /// moment this replacement's turn comes.
    pub old_text: String,
    pub new_text: String,
}

#[derive(InputObject, Debug, Clone)]
pub struct EditLoreEntryInput {
    pub lore_entry_id: Uuid,
    /// The `currentRevisionId` you read the entry at.
    pub base_revision_id: Uuid,
    /// Applied in order, each to the text the one before left.
    pub replacements: Vec<LoreReplacementInput>,
    /// Check the edit and show what it would change, saving nothing.
    #[graphql(default)]
    pub dry_run: bool,
}

/// A link the edit adds, as you would see it.
#[derive(SimpleObject, Debug, Clone, PartialEq, Eq)]
pub struct LoreEditLink {
    /// The name inside `[[…]]`.
    pub target: String,
    /// The entry it leads to, when it leads to an entry.
    pub entry_id: Option<Uuid>,
    pub title: Option<String>,
    /// Leads nowhere you can see.
    pub broken: bool,
}

/// What an edit did, or would do.
#[derive(SimpleObject, Debug, Clone)]
pub struct LoreEditResult {
    pub lore_entry_id: Uuid,
    /// The entry's revision now: the new one when saved.
    pub current_revision_id: Option<Uuid>,
    pub updated_at: NaiveDateTime,
    /// How many replacements were applied.
    pub applied: i32,
    /// False for a dry run, and when the replacements changed nothing.
    pub saved: bool,
    /// The change as a unified diff of the Markdown; empty when the text
    /// stays the same.
    pub diff: String,
    /// The `[[links]]` the change adds.
    pub added_links: Vec<LoreEditLink>,
}

fn database(_: sqlx::Error) -> Error {
    Error::new("Failed to read lore")
}

/// `targets` as `viewer` would see them followed.
async fn resolve_links_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    targets: Vec<String>,
) -> GraphQLResult<Vec<LoreEditLink>> {
    let reader = LinkReader::for_viewer_pg(conn, viewer, world_id)
        .await
        .map_err(database)?;
    let mut links = Vec::with_capacity(targets.len());
    for target in targets {
        let found = resolve_title_pg(conn, world_id, &target, &reader)
            .await
            .map_err(database)?;
        let link = match found {
            Some(LinkTarget::LoreEntry(id)) => {
                let title =
                    sqlx::query_scalar!("SELECT title FROM world_lore_entries WHERE id = $1", id)
                        .fetch_optional(&mut *conn)
                        .await
                        .map_err(database)?;
                LoreEditLink {
                    target,
                    entry_id: Some(id),
                    title,
                    broken: false,
                }
            }
            // An actor, item, ability or scene: a link, not to an entry.
            Some(_) => LoreEditLink {
                target,
                entry_id: None,
                title: None,
                broken: false,
            },
            None => LoreEditLink {
                target,
                entry_id: None,
                title: None,
                broken: true,
            },
        };
        links.push(link);
    }
    Ok(links)
}

/// Spec 117 US3/US7 core. `call` is the assistant's call, when it is one.
pub async fn edit_lore_entry_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: EditLoreEntryInput,
    call: Option<&crate::mcp::grant::McpCall>,
) -> GraphQLResult<LoreEditResult> {
    let entry_id = input.lore_entry_id;
    require_lore_permission(
        state,
        user_id,
        is_admin,
        entry_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    let viewer = Viewer::caller(user_id, is_admin);
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let entry = load_lore_entry_pg(&mut conn, entry_id)
        .await
        .map_err(database)?
        .ok_or_else(|| refused("NOT_FOUND", "lore entry not found"))?;
    crate::play_pause::gate::refuse_if_paused_pg(&mut conn, entry.world_id).await?;
    if entry.current_revision_id != Some(input.base_revision_id) {
        let current = entry
            .current_revision_id
            .map_or_else(|| "none".to_owned(), |id| id.to_string());
        return Err(refused(
            "CONFLICT",
            format!(
                "The entry changed since you read it: its current revision is {current}. Read it again and edit that."
            ),
        ));
    }
    let sight = SecretSight::for_viewer_pg(&mut conn, &viewer, entry.world_id).await;
    let seen = sight.content(entry_id, &entry.content);
    let pairs: Vec<(String, String)> = input
        .replacements
        .iter()
        .map(|r| (r.old_text.clone(), r.new_text.clone()))
        .collect();
    let edited = apply_replacements(&seen, &pairs).map_err(|e| refused(e.code(), e.message()))?;
    let applied = i32::try_from(pairs.len()).unwrap_or(i32::MAX);
    let diff = unified_diff(&seen, &edited, "current", "edited");
    let added = resolve_links_pg(
        &mut conn,
        viewer,
        entry.world_id,
        added_links(&seen, &edited),
    )
    .await?;
    drop(conn);

    let unsaved = LoreEditResult {
        lore_entry_id: entry_id,
        current_revision_id: entry.current_revision_id,
        updated_at: entry.updated_at,
        applied,
        saved: false,
        diff,
        added_links: added,
    };
    // FR-027: nothing to change, no revision.
    if input.dry_run || edited == seen {
        return Ok(unsaved);
    }

    let since = chrono::Utc::now().naive_utc();
    let saved = update_lore_entry_impl(
        state,
        user_id,
        is_admin,
        UpdateLoreEntryInput {
            lore_entry_id: entry_id,
            title: None,
            content: Some(edited),
            expected_current_revision_id: Some(input.base_revision_id),
        },
    )
    .await
    .map_err(to_graphql_error)?;
    if let Some(call) = call {
        record_edit(state, call, &saved, &pairs, since).await;
    }
    Ok(LoreEditResult {
        current_revision_id: saved.current_revision_id,
        updated_at: saved.updated_at,
        saved: true,
        ..unsaved
    })
}

/// Records the saved edit as the assistant's write: the AI-assisted mark,
/// provenance and its event (spec 107). Takes its own connection.
async fn record_edit(
    state: &AppState,
    call: &crate::mcp::grant::McpCall,
    saved: &crate::models::LoreEntry,
    pairs: &[(String, String)],
    since: NaiveDateTime,
) {
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return;
    };
    let bytes = pairs.iter().map(|(a, b)| a.len() + b.len()).sum();
    let written = crate::mcp::provenance::record_assistant_write_pg(
        &mut conn,
        &crate::mcp::provenance::AssistantWrite {
            kind: crate::mcp::provenance::Kind::LoreEntry,
            content_id: saved.id,
            world_id: Some(saved.world_id),
            connection_id: Some(call.connection_id),
            user_id: call.user_id,
            client_name: &call.client_name,
            tool: &call.tool,
            bytes,
            since,
        },
    )
    .await;
    if let Err(e) = written {
        tracing::warn!(error = %e, "could not record an assistant's lore edit");
    }
}

#[derive(Default)]
pub struct LoreAssistantMutation;

#[Object]
impl LoreAssistantMutation {
    /// Change part of a lore entry's Markdown by quoting it, without sending
    /// the whole text back. Read the entry with `loreEntryById` first and
    /// pass its `currentRevisionId` as `baseRevisionId`. Each replacement's
    /// `oldText` must occur exactly once in the text as you read it (quote
    /// enough around it), and they apply in order, each to what the one
    /// before left. All or nothing: if the entry changed since you read it
    /// (`CONFLICT`) or a quote is missing or ambiguous, nothing is saved and
    /// the refusal names the replacement. Set `dryRun` to see the diff and
    /// the links the change adds without saving. A saved edit is one
    /// revision; secrets you cannot see stay as they were.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn edit_lore_entry(
        &self,
        ctx: &Context<'_>,
        input: EditLoreEntryInput,
    ) -> GraphQLResult<LoreEditResult> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let call = ctx.data_opt::<crate::mcp::grant::McpCall>();
        edit_lore_entry_impl(state, user.user_id, user.is_admin, input, call).await
    }
}

#[cfg(test)]
#[path = "lore_assistant_edit_tests.rs"]
mod tests;
