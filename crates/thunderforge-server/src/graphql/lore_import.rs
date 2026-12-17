//! Spec 113 US4 (research R9): a wiki brought in by an assistant.
//!
//! One call per page writes an entry with its place in the tree, tags,
//! aliases and kind; each page remembers where it came from, so a re-run
//! updates only what nobody has edited since (FR-027) and the wiki's page
//! links become lore links by path in one call per world (FR-023). Every
//! write goes through the existing lore functions, so linking as you write,
//! events and the pause refusal apply as they do to anything else.

use std::collections::{BTreeSet, HashMap};

use async_graphql::{
    Context, Enum, Error, ErrorExtensions, InputObject, Object, Result as GraphQLResult,
    SimpleObject,
};
use chrono::NaiveDate;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::graphql::lore_recaps::SessionRecap;
use crate::graphql::mutations_lore::{
    CreateLoreEntryInput, LoreWriteError, UpdateLoreEntryInput, create_lore_entry_impl,
    load_lore_entry_pg, to_graphql_error, update_lore_entry_linking,
};
use crate::graphql::types::GraphQLLoreEntry;
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::mentions::{normalise_wiki_path, rewrite_wiki_links};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

const MAX_SOURCE_CHARS: usize = 200;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoreImportOutcome {
    Created,
    Updated,
    Unchanged,
    SkippedEdited,
    TitleClash,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreImportResult {
    pub outcome: LoreImportOutcome,
    pub entry: Option<GraphQLLoreEntry>,
    pub recap: Option<SessionRecap>,
    /// For SKIPPED_EDITED: who saved last.
    pub last_edited_by: Option<String>,
    /// Aliases, tags or a kind not added, with the reason.
    pub notes: Vec<String>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreImportLinkReport {
    pub entries_changed: i32,
    pub unresolved_paths: Vec<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct ImportLorePageInput {
    pub world_id: Uuid,
    /// A label for the wiki, such as its host name, so two never collide.
    pub source: String,
    /// The page's path in the wiki (`/en/factions/humming-order`).
    pub path: String,
    pub title: String,
    pub content: String,
    /// The path of the page this one files under, imported before it.
    pub parent_path: Option<String>,
    #[graphql(default)]
    pub hidden: bool,
    #[graphql(default)]
    pub tags: Vec<String>,
    #[graphql(default)]
    pub aliases: Vec<String>,
    /// A kind's key, as `worldLoreKinds` lists them.
    pub kind: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct ImportSessionRecapInput {
    pub world_id: Uuid,
    pub source: String,
    pub path: String,
    pub title: String,
    pub body: String,
    pub played_on: Option<NaiveDate>,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

fn plain(message: impl Into<String>) -> Error {
    Error::new(message.into()).extend_with(|_, ext| ext.set("code", "BAD_REQUEST"))
}

fn tidy_source(source: &str) -> GraphQLResult<String> {
    let source = source.trim();
    if source.is_empty() || source.chars().count() > MAX_SOURCE_CHARS {
        return Err(plain(format!(
            "a source needs at least one character and at most {MAX_SOURCE_CHARS}"
        )));
    }
    Ok(source.to_owned())
}

fn tidy_path(path: &str) -> GraphQLResult<String> {
    normalise_wiki_path(path).ok_or_else(|| plain(format!("\"{path}\" is not a page path")))
}

/// Whoever runs the world, the world unpaused.
async fn require_importer(state: &AppState, viewer: &Viewer, world_id: Uuid) -> GraphQLResult<()> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    if !viewer.runs_world_pg(&mut conn, world_id).await {
        return Err(Error::new("Only whoever runs the world imports lore")
            .extend_with(|_, ext| ext.set("code", "FORBIDDEN")));
    }
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(Error::from)
}

#[derive(Debug, Clone)]
struct SourceRow {
    id: Uuid,
    lore_entry_id: Option<Uuid>,
    session_recap_id: Option<Uuid>,
    imported_revision_id: Option<Uuid>,
    imported_at: chrono::NaiveDateTime,
}

async fn source_row(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    source: &str,
    path: &str,
) -> Result<Option<SourceRow>, sqlx::Error> {
    sqlx::query_as!(
        SourceRow,
        "SELECT id, lore_entry_id, session_recap_id, imported_revision_id, imported_at
         FROM world_lore_import_sources WHERE world_id = $1 AND source = $2 AND path = $3",
        world_id,
        source,
        path
    )
    .fetch_optional(&mut *conn)
    .await
}

/// Who wrote the entry's current revision, by name.
async fn last_editor(
    conn: &mut sqlx::PgConnection,
    entry: &LoreEntry,
) -> Result<Option<String>, sqlx::Error> {
    let Some(revision) = entry.current_revision_id else {
        return Ok(None);
    };
    sqlx::query_scalar!(
        "SELECT u.username FROM world_lore_revisions r JOIN users u ON u.id = r.author_id
         WHERE r.id = $1",
        revision
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The text without its `[[` and `]]`, so a page re-sent as it was reads
/// unchanged though linking as you write has linked it since.
fn unbracketed(text: &str) -> String {
    text.replace("[[", "").replace("]]", "")
}

/// Adds tags, aliases and a kind, each a note when refused (never fatal).
async fn add_extras(
    state: &AppState,
    viewer: Viewer,
    entry_id: Uuid,
    input: &ImportLorePageInput,
) -> Vec<String> {
    let mut notes = Vec::new();
    for tag in &input.tags {
        let added = crate::graphql::mutations_lore_tree::add_lore_tag_impl(
            state,
            viewer.user_id,
            viewer.is_admin,
            crate::graphql::mutations_lore_tree::LoreTagInput {
                lore_entry_id: entry_id,
                tag: tag.clone(),
            },
        )
        .await;
        if let Err(e) = added {
            notes.push(format!("tag \"{tag}\" not added: {e}"));
        }
    }
    let existing: BTreeSet<String> = {
        match crate::db::acquire(&state.pg).await {
            Ok(mut conn) => crate::graphql::lore_wiki::aliases_of(&mut conn, entry_id)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|a| a.alias.to_lowercase())
                .collect(),
            Err(_) => BTreeSet::new(),
        }
    };
    for alias in &input.aliases {
        if existing.contains(&alias.trim().to_lowercase()) {
            continue;
        }
        let added = crate::graphql::lore_wiki::add_lore_alias_impl(
            state,
            viewer.user_id,
            viewer.is_admin,
            entry_id,
            alias,
        )
        .await;
        if let Err(e) = added {
            notes.push(format!("alias \"{alias}\" not added: {}", e.message));
        }
    }
    if let Some(kind) = input.kind.as_deref().filter(|k| !k.trim().is_empty()) {
        let set = async {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
            let entry = crate::graphql::lore_kinds::set_lore_entry_kind_pg(
                &mut conn,
                &viewer,
                crate::graphql::lore_kinds::SetLoreEntryKindInput {
                    lore_entry_id: entry_id,
                    kind: Some(kind.trim().to_owned()),
                    values: Vec::new(),
                },
            )
            .await?;
            crate::lore_events::announce_entry_pg(&mut conn, entry.id, viewer.user_id).await;
            Ok::<_, Error>(())
        }
        .await;
        if let Err(e) = set {
            notes.push(format!("kind \"{kind}\" not set: {}", e.message));
        }
    }
    notes
}

/// The entry an earlier import of `parent_path` made, if any.
async fn parent_of(
    state: &AppState,
    world_id: Uuid,
    source: &str,
    parent_path: Option<&str>,
) -> GraphQLResult<Option<Uuid>> {
    let Some(raw) = parent_path.filter(|p| !p.trim().is_empty()) else {
        return Ok(None);
    };
    let path = tidy_path(raw)?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    Ok(source_row(&mut conn, world_id, source, &path)
        .await
        .map_err(database)?
        .and_then(|r| r.lore_entry_id))
}

/// Testable core of `importLorePage` (FR-021, FR-022, FR-027).
pub async fn import_lore_page_impl(
    state: &AppState,
    viewer: Viewer,
    input: ImportLorePageInput,
) -> GraphQLResult<LoreImportResult> {
    let world_id = input.world_id;
    let source = tidy_source(&input.source)?;
    let path = tidy_path(&input.path)?;
    require_importer(state, &viewer, world_id).await?;
    let parent = parent_of(state, world_id, &source, input.parent_path.as_deref()).await?;

    let (existing, clash) = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let row = source_row(&mut conn, world_id, &source, &path)
            .await
            .map_err(database)?;
        let clash = sqlx::query_scalar!(
            "SELECT id FROM world_lore_entries
             WHERE world_id = $1 AND lower(btrim(title)) = lower(btrim($2))
             ORDER BY created_at LIMIT 1",
            world_id,
            input.title
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(database)?;
        (row, clash)
    };

    let Some(row) = existing.filter(|r| r.lore_entry_id.is_some()) else {
        if clash.is_some() {
            return Ok(LoreImportResult {
                outcome: LoreImportOutcome::TitleClash,
                entry: None,
                recap: None,
                last_edited_by: None,
                notes: vec![format!(
                    "an entry the import did not make is already called \"{}\"",
                    input.title.trim()
                )],
            });
        }
        let made = create_lore_entry_impl(
            state,
            viewer.user_id,
            viewer.is_admin,
            CreateLoreEntryInput {
                world_id,
                title: input.title.trim().to_owned(),
                content: Some(input.content.clone()),
                hidden: Some(input.hidden),
            },
        )
        .await
        .map_err(to_graphql_error)?;
        if parent.is_some() {
            crate::graphql::mutations_lore_tree::move_lore_entry_impl(
                state,
                viewer.user_id,
                viewer.is_admin,
                crate::graphql::mutations_lore_tree::MoveLoreEntryInput {
                    lore_entry_id: made.id,
                    parent_id: parent,
                },
            )
            .await
            .map_err(|e| Error::new(e.to_string()))?;
        }
        let notes = add_extras(state, viewer, made.id, &input).await;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let entry = load_lore_entry_pg(&mut conn, made.id)
            .await
            .map_err(database)?
            .ok_or_else(|| Error::new("lore entry not found"))?;
        sqlx::query!(
            "INSERT INTO world_lore_import_sources
                 (id, world_id, source, path, lore_entry_id, imported_revision_id, imported_at,
                  created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, now(), $7, $7)",
            Uuid::now_v7(),
            world_id,
            source,
            path,
            entry.id,
            entry.current_revision_id,
            viewer.user_id,
        )
        .execute(&mut *conn)
        .await
        .map_err(database)?;
        return Ok(LoreImportResult {
            outcome: LoreImportOutcome::Created,
            entry: Some(GraphQLLoreEntry::from(entry)),
            recap: None,
            last_edited_by: None,
            notes,
        });
    };

    let entry_id = row.lore_entry_id.expect("filtered above");
    let (entry, editor) = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let entry = load_lore_entry_pg(&mut conn, entry_id)
            .await
            .map_err(database)?
            .ok_or_else(|| Error::new("lore entry not found"))?;
        let editor = last_editor(&mut conn, &entry).await.map_err(database)?;
        (entry, editor)
    };
    if entry.current_revision_id != row.imported_revision_id {
        return Ok(LoreImportResult {
            outcome: LoreImportOutcome::SkippedEdited,
            entry: Some(GraphQLLoreEntry::from(entry)),
            recap: None,
            last_edited_by: editor,
            notes: Vec::new(),
        });
    }
    let title = input.title.trim();
    let same = entry.title == title
        && (entry.content == input.content
            || unbracketed(&entry.content) == unbracketed(&input.content));
    let mut outcome = LoreImportOutcome::Unchanged;
    if !same {
        let saved = update_lore_entry_linking(
            state,
            viewer.user_id,
            viewer.is_admin,
            UpdateLoreEntryInput {
                lore_entry_id: entry_id,
                title: (entry.title != title).then(|| title.to_owned()),
                content: Some(input.content.clone()),
                expected_current_revision_id: row.imported_revision_id,
            },
            true,
        )
        .await;
        match saved {
            Ok(_) => outcome = LoreImportOutcome::Updated,
            Err(LoreWriteError::Conflict) => {
                return Ok(LoreImportResult {
                    outcome: LoreImportOutcome::SkippedEdited,
                    entry: Some(GraphQLLoreEntry::from(entry)),
                    recap: None,
                    last_edited_by: editor,
                    notes: Vec::new(),
                });
            }
            Err(e) => return Err(to_graphql_error(e)),
        }
    }
    let notes = add_extras(state, viewer, entry_id, &input).await;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let entry = load_lore_entry_pg(&mut conn, entry_id)
        .await
        .map_err(database)?
        .ok_or_else(|| Error::new("lore entry not found"))?;
    sqlx::query!(
        "UPDATE world_lore_import_sources
         SET imported_revision_id = $2, imported_at = now(), updated_by = $3, updated_at = now()
         WHERE id = $1",
        row.id,
        entry.current_revision_id,
        viewer.user_id,
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    Ok(LoreImportResult {
        outcome,
        entry: Some(GraphQLLoreEntry::from(entry)),
        recap: None,
        last_edited_by: None,
        notes,
    })
}

/// Testable core of `importSessionRecap` (FR-025, FR-027).
pub async fn import_session_recap_impl(
    state: &AppState,
    viewer: Viewer,
    input: ImportSessionRecapInput,
) -> GraphQLResult<LoreImportResult> {
    let world_id = input.world_id;
    let source = tidy_source(&input.source)?;
    let path = tidy_path(&input.path)?;
    require_importer(state, &viewer, world_id).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let row = source_row(&mut conn, world_id, &source, &path)
        .await
        .map_err(database)?;
    let Some(row) = row.filter(|r| r.session_recap_id.is_some()) else {
        let recap = crate::graphql::lore_recaps::create_session_recap_pg(
            &mut conn,
            &viewer,
            world_id,
            &input.title,
            &input.body,
            input.played_on,
        )
        .await?;
        sqlx::query!(
            "INSERT INTO world_lore_import_sources
                 (id, world_id, source, path, session_recap_id, imported_at, created_by, updated_by)
             SELECT $1, $2, $3, $4, r.id, r.updated_at, $5, $5
             FROM world_session_recaps r WHERE r.id = $6",
            Uuid::now_v7(),
            world_id,
            source,
            path,
            viewer.user_id,
            recap.id,
        )
        .execute(&mut *conn)
        .await
        .map_err(database)?;
        return Ok(LoreImportResult {
            outcome: LoreImportOutcome::Created,
            entry: None,
            recap: Some(recap),
            last_edited_by: None,
            notes: Vec::new(),
        });
    };
    let recap_id = row.session_recap_id.expect("filtered above");
    let current = sqlx::query!(
        "SELECT title, body, played_on, updated_at FROM world_session_recaps WHERE id = $1",
        recap_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(database)?;
    let recap_now = || async {
        let mut c = crate::db::acquire(&state.pg).await.map_err(database)?;
        crate::graphql::lore_recaps::world_session_recaps_pg(&mut c, world_id)
            .await
            .map(|all| all.into_iter().find(|r| r.id == recap_id))
    };
    if current.updated_at != row.imported_at {
        drop(conn);
        return Ok(LoreImportResult {
            outcome: LoreImportOutcome::SkippedEdited,
            entry: None,
            recap: recap_now().await?,
            last_edited_by: None,
            notes: Vec::new(),
        });
    }
    if current.title == input.title.trim()
        && current.body.trim() == input.body.trim()
        && current.played_on == input.played_on
    {
        drop(conn);
        return Ok(LoreImportResult {
            outcome: LoreImportOutcome::Unchanged,
            entry: None,
            recap: recap_now().await?,
            last_edited_by: None,
            notes: Vec::new(),
        });
    }
    let recap = crate::graphql::lore_recaps::update_session_recap_pg(
        &mut conn,
        &viewer,
        recap_id,
        &input.title,
        &input.body,
        input.played_on,
    )
    .await?;
    sqlx::query!(
        "UPDATE world_lore_import_sources s
         SET imported_at = r.updated_at, updated_by = $2, updated_at = now()
         FROM world_session_recaps r
         WHERE s.id = $1 AND r.id = s.session_recap_id",
        row.id,
        viewer.user_id,
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    Ok(LoreImportResult {
        outcome: LoreImportOutcome::Updated,
        entry: None,
        recap: Some(recap),
        last_edited_by: None,
        notes: Vec::new(),
    })
}

/// Testable core of `resolveImportedLoreLinks` (FR-023): every page and
/// recap `source` imported has its links to the wiki's pages rewritten as
/// lore links, one revision per changed entry. Returns the report and the
/// entries changed.
pub async fn resolve_imported_lore_links_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    source: &str,
) -> GraphQLResult<(LoreImportLinkReport, Vec<Uuid>)> {
    let source = tidy_source(source)?;
    require_importer(state, &viewer, world_id).await?;
    let (titles, entries, recaps) = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let rows = sqlx::query!(
            r#"SELECT s.id, s.path, s.lore_entry_id, s.session_recap_id, s.imported_revision_id,
                      e.title AS "title?"
               FROM world_lore_import_sources s
               LEFT JOIN world_lore_entries e ON e.id = s.lore_entry_id
               WHERE s.world_id = $1 AND s.source = $2"#,
            world_id,
            source
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(database)?;
        let titles: HashMap<String, String> = rows
            .iter()
            .filter_map(|r| Some((r.path.clone(), r.title.clone()?)))
            .collect();
        let entries: Vec<(Uuid, Uuid, Option<Uuid>)> = rows
            .iter()
            .filter_map(|r| Some((r.id, r.lore_entry_id?, r.imported_revision_id)))
            .collect();
        let recaps: Vec<(Uuid, Uuid)> = rows
            .iter()
            .filter_map(|r| Some((r.id, r.session_recap_id?)))
            .collect();
        (titles, entries, recaps)
    };
    let resolve = |path: &str| titles.get(path).cloned();
    let mut unresolved = BTreeSet::new();
    let mut changed = Vec::new();
    for (row_id, entry_id, imported) in entries {
        let entry = {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
            load_lore_entry_pg(&mut conn, entry_id)
                .await
                .map_err(database)?
        };
        let Some(entry) = entry else { continue };
        let rewrite = rewrite_wiki_links(&entry.content, resolve);
        unresolved.extend(rewrite.unresolved);
        if rewrite.text == entry.content {
            continue;
        }
        let saved = update_lore_entry_linking(
            state,
            viewer.user_id,
            viewer.is_admin,
            UpdateLoreEntryInput {
                lore_entry_id: entry_id,
                title: None,
                content: Some(rewrite.text),
                expected_current_revision_id: entry.current_revision_id,
            },
            false,
        )
        .await;
        let Ok(saved) = saved else { continue };
        changed.push(entry_id);
        // Still the import's own, so a re-run still recognises it.
        if imported == entry.current_revision_id {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
            sqlx::query!(
                "UPDATE world_lore_import_sources
                 SET imported_revision_id = $2, updated_by = $3, updated_at = now()
                 WHERE id = $1",
                row_id,
                saved.current_revision_id,
                viewer.user_id,
            )
            .execute(&mut *conn)
            .await
            .map_err(database)?;
        }
    }
    for (row_id, recap_id) in recaps {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        let current = sqlx::query!(
            "SELECT r.title, r.body, r.played_on, r.updated_at, s.imported_at
             FROM world_session_recaps r JOIN world_lore_import_sources s ON s.id = $2
             WHERE r.id = $1",
            recap_id,
            row_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(database)?;
        let Some(current) = current else { continue };
        let rewrite = rewrite_wiki_links(&current.body, resolve);
        unresolved.extend(rewrite.unresolved);
        if rewrite.text == current.body {
            continue;
        }
        crate::graphql::lore_recaps::update_session_recap_pg(
            &mut conn,
            &viewer,
            recap_id,
            &current.title,
            &rewrite.text,
            current.played_on,
        )
        .await?;
        if current.updated_at == current.imported_at {
            sqlx::query!(
                "UPDATE world_lore_import_sources s
                 SET imported_at = r.updated_at, updated_by = $2, updated_at = now()
                 FROM world_session_recaps r
                 WHERE s.id = $1 AND r.id = s.session_recap_id",
                row_id,
                viewer.user_id,
            )
            .execute(&mut *conn)
            .await
            .map_err(database)?;
        }
    }
    Ok((
        LoreImportLinkReport {
            entries_changed: changed.len() as i32,
            unresolved_paths: unresolved.into_iter().collect(),
        },
        changed,
    ))
}

/// Testable core of `loreImportSource`: the entry a page became.
pub async fn lore_import_source_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    source: &str,
    path: &str,
) -> GraphQLResult<Option<GraphQLLoreEntry>> {
    let source = tidy_source(source)?;
    let path = tidy_path(path)?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    if !viewer.runs_world_pg(&mut conn, world_id).await {
        return Err(Error::new("Only whoever runs the world imports lore")
            .extend_with(|_, ext| ext.set("code", "FORBIDDEN")));
    }
    let Some(entry_id) = source_row(&mut conn, world_id, &source, &path)
        .await
        .map_err(database)?
        .and_then(|r| r.lore_entry_id)
    else {
        return Ok(None);
    };
    Ok(load_lore_entry_pg(&mut conn, entry_id)
        .await
        .map_err(database)?
        .map(GraphQLLoreEntry::from))
}

#[derive(Default)]
pub struct LoreImportQuery;

#[Object]
impl LoreImportQuery {
    /// The entry a wiki page became when it was imported, or null.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_import_source(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        source: String,
        path: String,
    ) -> GraphQLResult<Option<GraphQLLoreEntry>> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        lore_import_source_impl(app_state(ctx)?, viewer, world_id, &source, &path).await
    }
}

#[derive(Default)]
pub struct LoreImportMutation;

#[Object]
impl LoreImportMutation {
    /// Bring in one wiki page as an entry, with its place in the tree,
    /// tags, aliases and kind, in one call. Re-sent, it updates the entry
    /// only while nobody has edited it since.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn import_lore_page(
        &self,
        ctx: &Context<'_>,
        input: ImportLorePageInput,
    ) -> GraphQLResult<LoreImportResult> {
        authenticated_user(ctx)?;
        let since = chrono::Utc::now().naive_utc();
        let state = app_state(ctx)?;
        let world_id = input.world_id;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let result = import_lore_page_impl(state, viewer, input).await?;
        if matches!(
            result.outcome,
            LoreImportOutcome::Created | LoreImportOutcome::Updated
        ) && let Some(entry) = &result.entry
        {
            crate::lore_events::mark_assistant_lore_writes(
                ctx,
                state,
                world_id,
                &[entry.id],
                since,
            )
            .await;
        }
        Ok(result)
    }

    /// Bring in one session's notes as a recap, with the same re-run rule.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn import_session_recap(
        &self,
        ctx: &Context<'_>,
        input: ImportSessionRecapInput,
    ) -> GraphQLResult<LoreImportResult> {
        authenticated_user(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, input.world_id).await?;
        import_session_recap_impl(app_state(ctx)?, viewer, input).await
    }

    /// Turn every imported page's links to the wiki's pages into lore
    /// links, by path. Links to pages never imported ask for a title.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn resolve_imported_lore_links(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        source: String,
    ) -> GraphQLResult<LoreImportLinkReport> {
        authenticated_user(ctx)?;
        let since = chrono::Utc::now().naive_utc();
        let state = app_state(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let (report, changed) =
            resolve_imported_lore_links_impl(state, viewer, world_id, &source).await?;
        crate::lore_events::mark_assistant_lore_writes(ctx, state, world_id, &changed, since).await;
        Ok(report)
    }
}

#[cfg(test)]
#[path = "lore_import_tests.rs"]
mod tests;
