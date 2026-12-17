//! Spec 113 US3 (research R7): how entries are related.
//!
//! A relationship joins two entries of one world by a type, read one way
//! from its source and the other from its target. A reader sees one only
//! when they may see both entries and, unless they run the world, it is not
//! the Game Master's alone (FR-016). The lore tree's filing is separate
//! (FR-020): neither writes the other.

use std::collections::{HashMap, HashSet};

use async_graphql::{
    Context, Error, ErrorExtensions, InputObject, Object, Result as GraphQLResult, SimpleObject,
};
use uuid::Uuid;

use crate::auth::lore_visibility::{LoreVisibility, is_lore_visible_pg, retain_visible_pg};
use crate::auth::permissioned_entities::require_lore_permission_on;
use crate::auth::viewer::Viewer;
use crate::graphql::lore_relationship_types::{
    LoreRelationshipType, WorldTypeRow, database, plain, resolve_type_pg, world_types_pg,
};
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::lore_events::{LoreChange, announce_lore_changed_pg};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

pub const MAX_NOTE_CHARS: usize = 280;

#[derive(Debug, Clone)]
pub struct RelationshipRow {
    pub id: Uuid,
    pub world_id: Uuid,
    pub source_lore_entry_id: Uuid,
    pub target_lore_entry_id: Uuid,
    pub builtin_type: Option<String>,
    pub custom_type_id: Option<Uuid>,
    pub note: Option<String>,
    pub gm_only: bool,
    pub via_assistant_write_id: Option<i64>,
}

/// A relationship and both its entries, as one reader may see them.
#[derive(Debug, Clone)]
pub struct VisibleRelationship {
    pub row: RelationshipRow,
    pub source: LoreEntry,
    pub target: LoreEntry,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreRelationship {
    pub id: Uuid,
    pub source: GraphQLLoreEntry,
    pub target: GraphQLLoreEntry,
    #[graphql(name = "type")]
    pub relationship_type: LoreRelationshipType,
    pub note: Option<String>,
    /// Present only for whoever runs the world.
    pub gm_only: Option<bool>,
    pub ai_assisted: bool,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreEntryRelationship {
    pub relationship: LoreRelationship,
    /// The wording as read from the entry asked about.
    pub wording: String,
    pub other: GraphQLLoreEntry,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreGraphNode {
    pub entry: GraphQLLoreEntry,
    pub kind: Option<String>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreGraph {
    pub nodes: Vec<LoreGraphNode>,
    pub edges: Vec<LoreRelationship>,
    /// Types used by the edges this reader sees (FR-039).
    pub types: Vec<LoreRelationshipType>,
}

#[derive(InputObject, Debug, Clone)]
pub struct AddLoreRelationshipInput {
    pub source_entry_id: Uuid,
    pub target_entry_id: Uuid,
    /// A built-in key (`member_of`) or one of the world's own types' ids.
    #[graphql(name = "type")]
    pub relationship_type: String,
    /// Read the type backwards from the source: "child of" is `parent_of`
    /// reversed.
    #[graphql(default = false)]
    pub reversed: bool,
    pub note: Option<String>,
    pub gm_only: Option<bool>,
}

fn not_found() -> Error {
    Error::new("relationship not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

fn entry_not_found() -> Error {
    Error::new("lore entry not found").extend_with(|_, ext| ext.set("code", "NOT_FOUND"))
}

fn normalise_note(note: Option<&str>) -> GraphQLResult<Option<String>> {
    let Some(note) = note.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(plain(format!(
            "a note may be at most {MAX_NOTE_CHARS} characters"
        )));
    }
    Ok(Some(note.to_owned()))
}

/// Where a relationship is stored: both-ways types smaller id first, so the
/// same pair is never stored twice (research R7).
pub fn stored_pair(source: Uuid, target: Uuid, both_ways: bool, reversed: bool) -> (Uuid, Uuid) {
    if both_ways {
        (source.min(target), source.max(target))
    } else if reversed {
        (target, source)
    } else {
        (source, target)
    }
}

async fn rows_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    entry: Option<Uuid>,
) -> Result<Vec<RelationshipRow>, sqlx::Error> {
    sqlx::query_as!(
        RelationshipRow,
        "SELECT id, world_id, source_lore_entry_id, target_lore_entry_id, builtin_type,
                custom_type_id, note, gm_only, via_assistant_write_id
         FROM world_lore_relationships
         WHERE world_id = $1
           AND ($2::uuid IS NULL OR source_lore_entry_id = $2 OR target_lore_entry_id = $2)
         ORDER BY created_at, id",
        world_id,
        entry,
    )
    .fetch_all(&mut *conn)
    .await
}

async fn row_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<RelationshipRow>, sqlx::Error> {
    sqlx::query_as!(
        RelationshipRow,
        "SELECT id, world_id, source_lore_entry_id, target_lore_entry_id, builtin_type,
                custom_type_id, note, gm_only, via_assistant_write_id
         FROM world_lore_relationships WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The relationships of a world (or of one entry in it) `viewer` may see.
pub async fn visible_relationships_pg(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    entry: Option<Uuid>,
) -> Result<Vec<VisibleRelationship>, sqlx::Error> {
    let rows = rows_pg(conn, world_id, entry).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let runs = viewer.runs_world_pg(conn, world_id).await;
    let ids: Vec<Uuid> = rows
        .iter()
        .flat_map(|r| [r.source_lore_entry_id, r.target_lore_entry_id])
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let entries = crate::graphql::queries::lore::lore_entries_by_ids(conn, &ids).await?;
    let entries = retain_visible_pg(conn, viewer, world_id, entries, |e| LoreVisibility {
        id: e.id,
        hidden: e.hidden,
    })
    .await?;
    let by_id: HashMap<Uuid, LoreEntry> = entries.into_iter().map(|e| (e.id, e)).collect();
    Ok(rows
        .into_iter()
        .filter(|r| runs || !r.gm_only)
        .filter_map(|row| {
            let source = by_id.get(&row.source_lore_entry_id)?.clone();
            let target = by_id.get(&row.target_lore_entry_id)?.clone();
            Some(VisibleRelationship {
                row,
                source,
                target,
            })
        })
        .collect())
}

/// [`visible_relationships_pg`] on a connection of its own.
pub async fn visible_relationships(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    entry: Option<Uuid>,
) -> GraphQLResult<Vec<VisibleRelationship>> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    visible_relationships_pg(&mut conn, viewer, world_id, entry)
        .await
        .map_err(database)
}

fn type_of(row: &RelationshipRow, world_types: &[WorldTypeRow]) -> Option<LoreRelationshipType> {
    match (&row.builtin_type, row.custom_type_id) {
        (Some(key), _) => thunderforge_core::lore_relationships::builtin_relationship_type(key)
            .map(LoreRelationshipType::from),
        (None, Some(id)) => world_types
            .iter()
            .find(|t| t.id == id)
            .map(LoreRelationshipType::from),
        (None, None) => None,
    }
}

fn to_graphql(
    rel: &VisibleRelationship,
    world_types: &[WorldTypeRow],
    runs: bool,
) -> Option<LoreRelationship> {
    Some(LoreRelationship {
        id: rel.row.id,
        source: GraphQLLoreEntry::from(rel.source.clone()),
        target: GraphQLLoreEntry::from(rel.target.clone()),
        relationship_type: type_of(&rel.row, world_types)?,
        note: rel.row.note.clone(),
        gm_only: runs.then_some(rel.row.gm_only),
        ai_assisted: rel.row.via_assistant_write_id.is_some(),
    })
}

/// Testable core of `loreEntryRelationships`: both directions, worded as
/// read from the entry, grouped by type then by the other entry's title.
pub async fn lore_entry_relationships_impl(
    state: &AppState,
    viewer: Viewer,
    lore_entry_id: Uuid,
) -> GraphQLResult<Vec<LoreEntryRelationship>> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    if !is_lore_visible_pg(&mut conn, viewer, lore_entry_id)
        .await
        .map_err(database)?
    {
        return Err(entry_not_found());
    }
    let Some(world_id) = sqlx::query_scalar!(
        "SELECT world_id FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    else {
        return Err(entry_not_found());
    };
    let runs = viewer.runs_world_pg(&mut conn, world_id).await;
    let world_types = world_types_pg(&mut conn, world_id)
        .await
        .map_err(database)?;
    let rels = visible_relationships_pg(&mut conn, viewer, world_id, Some(lore_entry_id))
        .await
        .map_err(database)?;
    let mut out: Vec<LoreEntryRelationship> = rels
        .iter()
        .filter_map(|rel| {
            let relationship = to_graphql(rel, &world_types, runs)?;
            let from_source = rel.row.source_lore_entry_id == lore_entry_id;
            let wording = if from_source {
                relationship.relationship_type.forward.clone()
            } else {
                relationship
                    .relationship_type
                    .reverse
                    .clone()
                    .unwrap_or_else(|| relationship.relationship_type.forward.clone())
            };
            let other = if from_source {
                relationship.target.clone()
            } else {
                relationship.source.clone()
            };
            Some(LoreEntryRelationship {
                relationship,
                wording,
                other,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        a.wording.cmp(&b.wording).then_with(|| {
            a.other
                .title
                .to_lowercase()
                .cmp(&b.other.title.to_lowercase())
        })
    });
    Ok(out)
}

/// Testable core of `worldLoreGraph` (FR-017): every entry the reader may
/// see, the relationships among them they may see, and those edges' types.
pub async fn world_lore_graph_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<LoreGraph> {
    let entries =
        crate::graphql::queries::lore::world_lore_entries_for(state, viewer, world_id).await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let runs = viewer.runs_world_pg(&mut conn, world_id).await;
    let world_types = world_types_pg(&mut conn, world_id)
        .await
        .map_err(database)?;
    let rels = visible_relationships_pg(&mut conn, viewer, world_id, None)
        .await
        .map_err(database)?;
    let edges: Vec<LoreRelationship> = rels
        .iter()
        .filter_map(|r| to_graphql(r, &world_types, runs))
        .collect();
    let mut types: Vec<LoreRelationshipType> = Vec::new();
    for edge in &edges {
        if !types.iter().any(|t| t.key == edge.relationship_type.key) {
            types.push(edge.relationship_type.clone());
        }
    }
    types.sort_by(|a, b| b.built_in.cmp(&a.built_in).then(a.forward.cmp(&b.forward)));
    let nodes = entries
        .into_iter()
        .map(|e| LoreGraphNode {
            kind: e.kind.clone(),
            entry: GraphQLLoreEntry::from(e),
        })
        .collect();
    Ok(LoreGraph {
        nodes,
        edges,
        types,
    })
}

/// Editor on either end of `row` (research R7: who may change it).
async fn require_editor_of(
    conn: &mut sqlx::PgConnection,
    viewer: &Viewer,
    row: &RelationshipRow,
) -> GraphQLResult<()> {
    for id in [row.source_lore_entry_id, row.target_lore_entry_id] {
        if require_lore_permission_on(
            conn,
            viewer.user_id,
            viewer.is_admin,
            id,
            ActorPermissionLevel::Editor,
        )
        .await
        .is_ok()
        {
            return Ok(());
        }
    }
    Err(not_found())
}

async fn hidden_either(
    conn: &mut sqlx::PgConnection,
    a: Uuid,
    b: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        r#"SELECT bool_or(hidden) AS "hidden!" FROM world_lore_entries WHERE id = $1 OR id = $2"#,
        a,
        b
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap_or(false))
}

async fn announce(
    conn: &mut sqlx::PgConnection,
    row: &RelationshipRow,
    gm_only: bool,
    caller: Uuid,
) {
    let hidden = hidden_either(conn, row.source_lore_entry_id, row.target_lore_entry_id)
        .await
        .unwrap_or(true);
    announce_lore_changed_pg(
        conn,
        row.world_id,
        LoreChange::Relationship {
            ids: [row.source_lore_entry_id, row.target_lore_entry_id],
            gm_only: gm_only || hidden,
        },
        caller,
    )
    .await;
}

async fn answer(
    conn: &mut sqlx::PgConnection,
    viewer: Viewer,
    row: &RelationshipRow,
) -> GraphQLResult<LoreRelationship> {
    let runs = viewer.runs_world_pg(conn, row.world_id).await;
    let world_types = world_types_pg(conn, row.world_id).await.map_err(database)?;
    let entries = crate::graphql::queries::lore::lore_entries_by_ids(
        conn,
        &[row.source_lore_entry_id, row.target_lore_entry_id],
    )
    .await
    .map_err(database)?;
    let find = |id: Uuid| entries.iter().find(|e| e.id == id).cloned();
    let rel = VisibleRelationship {
        row: row.clone(),
        source: find(row.source_lore_entry_id).ok_or_else(entry_not_found)?,
        target: find(row.target_lore_entry_id).ok_or_else(entry_not_found)?,
    };
    to_graphql(&rel, &world_types, runs).ok_or_else(not_found)
}

fn duplicate_or(e: sqlx::Error) -> Error {
    match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            plain("that relationship already exists")
        }
        e => database(e),
    }
}

/// Testable core of `addLoreRelationship` (FR-012 to FR-014).
pub async fn add_lore_relationship_impl(
    state: &AppState,
    viewer: Viewer,
    input: AddLoreRelationshipInput,
) -> GraphQLResult<LoreRelationship> {
    if input.source_entry_id == input.target_entry_id {
        return Err(plain("an entry cannot be related to itself"));
    }
    let note = normalise_note(input.note.as_deref())?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    require_lore_permission_on(
        &mut conn,
        viewer.user_id,
        viewer.is_admin,
        input.source_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await
    .map_err(|_| entry_not_found())?;
    let worlds = sqlx::query!(
        "SELECT id, world_id FROM world_lore_entries WHERE id = $1 OR id = $2",
        input.source_entry_id,
        input.target_entry_id,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let world_id = worlds
        .iter()
        .find(|r| r.id == input.source_entry_id)
        .map(|r| r.world_id)
        .ok_or_else(entry_not_found)?;
    if !worlds
        .iter()
        .any(|r| r.id == input.target_entry_id && r.world_id == world_id)
        || !is_lore_visible_pg(&mut conn, viewer, input.target_entry_id)
            .await
            .map_err(database)?
    {
        return Err(entry_not_found());
    }
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(Error::from)?;
    let gm_only = input.gm_only.unwrap_or(false);
    if gm_only && !viewer.runs_world_pg(&mut conn, world_id).await {
        return Err(plain(
            "only whoever runs the world keeps a relationship to themselves",
        ));
    }
    let kind = resolve_type_pg(&mut conn, world_id, &input.relationship_type).await?;
    if kind.retired() {
        return Err(plain("that type is retired; restore it or choose another"));
    }
    let (source, target) = stored_pair(
        input.source_entry_id,
        input.target_entry_id,
        kind.both_ways(),
        input.reversed,
    );
    let row = sqlx::query_as!(
        RelationshipRow,
        "INSERT INTO world_lore_relationships
             (id, world_id, source_lore_entry_id, target_lore_entry_id, builtin_type,
              custom_type_id, note, gm_only, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
         RETURNING id, world_id, source_lore_entry_id, target_lore_entry_id, builtin_type,
                   custom_type_id, note, gm_only, via_assistant_write_id",
        Uuid::now_v7(),
        world_id,
        source,
        target,
        kind.builtin_key(),
        kind.world_type_id(),
        note,
        gm_only,
        viewer.user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(duplicate_or)?;
    announce(&mut conn, &row, row.gm_only, viewer.user_id).await;
    answer(&mut conn, viewer, &row).await
}

/// Testable core of `updateLoreRelationship`: its note, and whether it is
/// the Game Master's alone (whoever runs the world only).
pub async fn update_lore_relationship_impl(
    state: &AppState,
    viewer: Viewer,
    relationship_id: Uuid,
    note: Option<String>,
    gm_only: Option<bool>,
) -> GraphQLResult<LoreRelationship> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let row = row_pg(&mut conn, relationship_id)
        .await
        .map_err(database)?
        .ok_or_else(not_found)?;
    let runs = viewer.runs_world_pg(&mut conn, row.world_id).await;
    if row.gm_only && !runs {
        return Err(not_found());
    }
    require_editor_of(&mut conn, &viewer, &row).await?;
    refuse_if_paused_pg(&mut conn, row.world_id)
        .await
        .map_err(Error::from)?;
    if gm_only.is_some() && !runs {
        return Err(plain(
            "only whoever runs the world keeps a relationship to themselves",
        ));
    }
    let note = match note {
        Some(n) => normalise_note(Some(&n))?,
        None => row.note.clone(),
    };
    let updated = sqlx::query_as!(
        RelationshipRow,
        "UPDATE world_lore_relationships
         SET note = $2, gm_only = $3, updated_by = $4, updated_at = now()
         WHERE id = $1
         RETURNING id, world_id, source_lore_entry_id, target_lore_entry_id, builtin_type,
                   custom_type_id, note, gm_only, via_assistant_write_id",
        relationship_id,
        note,
        gm_only.unwrap_or(row.gm_only),
        viewer.user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(database)?;
    // Shown or hidden from players: either way it was the Game Master's
    // alone at one end of the change.
    announce(
        &mut conn,
        &updated,
        row.gm_only && updated.gm_only,
        viewer.user_id,
    )
    .await;
    answer(&mut conn, viewer, &updated).await
}

/// Testable core of `removeLoreRelationship`.
pub async fn remove_lore_relationship_impl(
    state: &AppState,
    viewer: Viewer,
    relationship_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let Some(row) = row_pg(&mut conn, relationship_id).await.map_err(database)? else {
        return Ok(false);
    };
    if row.gm_only && !viewer.runs_world_pg(&mut conn, row.world_id).await {
        return Ok(false);
    }
    require_editor_of(&mut conn, &viewer, &row).await?;
    refuse_if_paused_pg(&mut conn, row.world_id)
        .await
        .map_err(Error::from)?;
    let gone = sqlx::query!(
        "DELETE FROM world_lore_relationships WHERE id = $1",
        relationship_id
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?
    .rows_affected();
    if gone > 0 {
        announce(&mut conn, &row, row.gm_only, viewer.user_id).await;
    }
    Ok(gone > 0)
}

/// Testable core of `moveLoreRelationships` (FR-038): every relationship
/// of a world type moved to another type, in one transaction; those that
/// would duplicate one already there stay and are returned.
pub async fn move_lore_relationships_impl(
    state: &AppState,
    viewer: Viewer,
    from_type_id: Uuid,
    to_type: &str,
) -> GraphQLResult<Vec<LoreRelationship>> {
    use sqlx::Connection as _;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_lore_relationship_types WHERE id = $1",
        from_type_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .ok_or_else(|| plain("relationship type not found"))?;
    if !viewer.runs_world_pg(&mut conn, world_id).await {
        return Err(plain("relationship type not found"));
    }
    refuse_if_paused_pg(&mut conn, world_id)
        .await
        .map_err(Error::from)?;
    let to = resolve_type_pg(&mut conn, world_id, to_type).await?;
    if to.world_type_id() == Some(from_type_id) {
        return Err(plain("choose another type to move them to"));
    }
    if to.retired() {
        return Err(plain("that type is retired; restore it or choose another"));
    }
    let mut left = Vec::new();
    let mut moved = Vec::new();
    {
        let mut tx = conn.begin().await.map_err(database)?;
        let rows = sqlx::query_as!(
            RelationshipRow,
            "SELECT id, world_id, source_lore_entry_id, target_lore_entry_id, builtin_type,
                    custom_type_id, note, gm_only, via_assistant_write_id
             FROM world_lore_relationships WHERE custom_type_id = $1
             ORDER BY created_at, id
             FOR UPDATE",
            from_type_id
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(database)?;
        for row in rows {
            let (source, target) = stored_pair(
                row.source_lore_entry_id,
                row.target_lore_entry_id,
                to.both_ways(),
                false,
            );
            let taken = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                       SELECT 1 FROM world_lore_relationships
                       WHERE source_lore_entry_id = $1 AND target_lore_entry_id = $2
                         AND (builtin_type = $3 OR custom_type_id = $4)
                   ) AS "taken!""#,
                source,
                target,
                to.builtin_key(),
                to.world_type_id(),
            )
            .fetch_one(&mut *tx)
            .await
            .map_err(database)?;
            if taken {
                left.push(row);
                continue;
            }
            sqlx::query!(
                "UPDATE world_lore_relationships
                 SET source_lore_entry_id = $2, target_lore_entry_id = $3, builtin_type = $4,
                     custom_type_id = $5, updated_by = $6, updated_at = now()
                 WHERE id = $1",
                row.id,
                source,
                target,
                to.builtin_key(),
                to.world_type_id(),
                viewer.user_id,
            )
            .execute(&mut *tx)
            .await
            .map_err(database)?;
            moved.push(row);
        }
        tx.commit().await.map_err(database)?;
    }
    for row in &moved {
        announce(&mut conn, row, row.gm_only, viewer.user_id).await;
    }
    let mut answers = Vec::with_capacity(left.len());
    for row in &left {
        answers.push(answer(&mut conn, viewer, row).await?);
    }
    Ok(answers)
}

/// When the request is an assistant's call, mark the relationship as its
/// write (FR-019). Takes its own connection; call it holding none.
async fn mark_assistant_relationship(
    ctx: &Context<'_>,
    state: &AppState,
    rel: &mut LoreRelationship,
) {
    let Some(call) = ctx.data_opt::<crate::mcp::grant::McpCall>() else {
        return;
    };
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return;
    };
    let written = crate::mcp::provenance::record_assistant_write_pg(
        &mut conn,
        &crate::mcp::provenance::AssistantWrite {
            kind: crate::mcp::provenance::Kind::LoreEntry,
            content_id: rel.source.id,
            world_id: Some(rel.source.world_id),
            connection_id: Some(call.connection_id),
            user_id: call.user_id,
            client_name: &call.client_name,
            tool: &call.tool,
            bytes: 0,
            // Nothing in the entry's text changed: no revision is this one.
            since: chrono::Utc::now().naive_utc(),
        },
    )
    .await;
    if let Ok(write_id) = written {
        let marked = sqlx::query!(
            "UPDATE world_lore_relationships SET via_assistant_write_id = $2 WHERE id = $1",
            rel.id,
            write_id
        )
        .execute(&mut *conn)
        .await;
        if marked.is_ok() {
            rel.ai_assisted = true;
        }
    }
}

#[derive(Default)]
pub struct LoreRelationshipsQuery;

#[Object]
impl LoreRelationshipsQuery {
    /// An entry's relationships in both directions, worded from it, as the
    /// caller may see them.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_entry_relationships(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<Vec<LoreEntryRelationship>> {
        let world_id =
            crate::graphql::queries::lore::world_id_for_lore_entry(ctx, lore_entry_id).await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        lore_entry_relationships_impl(app_state(ctx)?, viewer, lore_entry_id).await
    }

    /// The world's entries and their relationships, as the caller may see
    /// them, with the types those relationships use.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_lore_graph(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<LoreGraph> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        world_lore_graph_impl(app_state(ctx)?, viewer, world_id).await
    }
}

async fn viewer_for_relationship(ctx: &Context<'_>, id: Uuid) -> GraphQLResult<Viewer> {
    let state = app_state(ctx)?;
    let world_id = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        row_pg(&mut conn, id)
            .await
            .map_err(database)?
            .ok_or_else(not_found)?
            .world_id
    };
    crate::auth::viewer::viewer_for(ctx, world_id).await
}

#[derive(Default)]
pub struct LoreRelationshipsMutation;

#[Object]
impl LoreRelationshipsMutation {
    /// Relate one entry to another by a type, with an optional note.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn add_lore_relationship(
        &self,
        ctx: &Context<'_>,
        input: AddLoreRelationshipInput,
    ) -> GraphQLResult<LoreRelationship> {
        authenticated_user(ctx)?;
        let state = app_state(ctx)?;
        let world_id =
            crate::graphql::queries::lore::world_id_for_lore_entry(ctx, input.source_entry_id)
                .await?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let mut rel = add_lore_relationship_impl(state, viewer, input).await?;
        mark_assistant_relationship(ctx, state, &mut rel).await;
        Ok(rel)
    }

    /// Change a relationship's note, or whether only whoever runs the world
    /// sees it.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn update_lore_relationship(
        &self,
        ctx: &Context<'_>,
        relationship_id: Uuid,
        note: Option<String>,
        gm_only: Option<bool>,
    ) -> GraphQLResult<LoreRelationship> {
        let state = app_state(ctx)?;
        let viewer = viewer_for_relationship(ctx, relationship_id).await?;
        let mut rel =
            update_lore_relationship_impl(state, viewer, relationship_id, note, gm_only).await?;
        mark_assistant_relationship(ctx, state, &mut rel).await;
        Ok(rel)
    }

    /// Remove a relationship.
    #[graphql(directive = mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn remove_lore_relationship(
        &self,
        ctx: &Context<'_>,
        relationship_id: Uuid,
    ) -> GraphQLResult<bool> {
        let viewer = viewer_for_relationship(ctx, relationship_id).await?;
        remove_lore_relationship_impl(app_state(ctx)?, viewer, relationship_id).await
    }

    /// Move every relationship of a world type to another type. Returns
    /// those left in place because the other type already joins the pair.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn move_lore_relationships(
        &self,
        ctx: &Context<'_>,
        from_type_id: Uuid,
        to_type: String,
    ) -> GraphQLResult<Vec<LoreRelationship>> {
        let state = app_state(ctx)?;
        let world_id = {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
            sqlx::query_scalar!(
                "SELECT world_id FROM world_lore_relationship_types WHERE id = $1",
                from_type_id
            )
            .fetch_optional(&mut *conn)
            .await
            .map_err(database)?
            .ok_or_else(|| plain("relationship type not found"))?
        };
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        move_lore_relationships_impl(state, viewer, from_type_id, &to_type).await
    }
}

#[cfg(test)]
#[path = "lore_relationships_tests.rs"]
mod tests;
