//! Spec 113 US2: link the whole world.
//!
//! Every link linking as you write would make, across every entry, offered
//! to whoever runs the world to accept or reject (research R5). Nothing is
//! stored: proposals are worked out from the text each time. Accepting
//! writes one revision per changed entry, never over a newer save (FR-010);
//! rejecting records the same refusal an undo does (FR-009).

use std::collections::{HashMap, HashSet};

use async_graphql::{
    Context, Enum, Error, ErrorExtensions, InputObject, Object, Result as GraphQLResult,
    SimpleObject,
};
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::graphql::lore_autolink::{link_text, not_yet_linked};
use crate::graphql::mutations_lore::{LoreWriteError, UpdateLoreEntryInput, to_graphql_error};
use crate::graphql::types::GraphQLLoreEntry;
use crate::graphql::{app_state, authenticated_user};
use crate::markdown::mentions::{first_mentions, sentence_around};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreLinkProposal {
    pub target: GraphQLLoreEntry,
    /// The target's id, for a caller that reads one level deep.
    pub target_id: Uuid,
    pub words: String,
    pub sentence: String,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreLinkProposalGroup {
    pub source_entry: GraphQLLoreEntry,
    pub expected_revision_id: Option<Uuid>,
    pub proposals: Vec<LoreLinkProposal>,
}

#[derive(InputObject, Debug, Clone)]
pub struct LoreProposalDecision {
    pub source_entry_id: Uuid,
    pub expected_revision_id: Option<Uuid>,
    pub accept_target_ids: Vec<Uuid>,
    pub reject_target_ids: Vec<Uuid>,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoreProposalOutcome {
    Linked,
    ChangedSince,
    NothingToDo,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LoreProposalResult {
    pub source_entry_id: Uuid,
    pub outcome: LoreProposalOutcome,
    pub linked: i32,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

fn forbidden() -> Error {
    Error::new("Only whoever runs the world sees this")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

/// What the whole world may be linked to: every entry's names, the names
/// two entries share, and the pairs someone refused. Read once per request.
struct WorldTargets {
    /// Entries that are not hidden, with the names no other entry uses.
    open: Vec<(Uuid, Vec<String>)>,
    refused: HashSet<(Uuid, Uuid)>,
}

impl WorldTargets {
    async fn load(conn: &mut sqlx::PgConnection, world_id: Uuid) -> Result<Self, sqlx::Error> {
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
               WHERE NOT n.hidden AND lower(btrim(n.name)) NOT IN (SELECT key FROM shared)
               ORDER BY n.id"#,
            world_id,
        )
        .fetch_all(&mut *conn)
        .await?;
        let mut open: Vec<(Uuid, Vec<String>)> = Vec::new();
        for row in rows {
            match open.last_mut() {
                Some((id, names)) if *id == row.id => names.push(row.name),
                _ => open.push((row.id, vec![row.name])),
            }
        }
        let refused = sqlx::query!(
            "SELECT r.source_lore_entry_id, r.target_lore_entry_id
             FROM world_lore_link_refusals r
             JOIN world_lore_entries e ON e.id = r.source_lore_entry_id
             WHERE e.world_id = $1",
            world_id
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| (r.source_lore_entry_id, r.target_lore_entry_id))
        .collect();
        Ok(Self { open, refused })
    }

    /// What `source` may link to in `text` (research R2's eligibility).
    fn for_source(&self, source: Uuid, text: &str) -> Vec<(Uuid, Vec<String>)> {
        let targets = self
            .open
            .iter()
            .filter(|(id, _)| *id != source && !self.refused.contains(&(source, *id)))
            .cloned()
            .collect();
        not_yet_linked(text, targets)
    }
}

async fn world_entries(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Vec<LoreEntry>, sqlx::Error> {
    sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE world_id = $1
         ORDER BY title ASC, id ASC",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
}

/// Testable core of `loreLinkProposals`: every source entry with at least
/// one proposal, for whoever runs the world (FR-008).
pub async fn lore_link_proposals_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<Vec<LoreLinkProposalGroup>> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
    if !viewer.runs_world_pg(&mut conn, world_id).await {
        return Err(forbidden());
    }
    let world = WorldTargets::load(&mut conn, world_id)
        .await
        .map_err(database)?;
    let entries = world_entries(&mut conn, world_id).await.map_err(database)?;
    let by_id: HashMap<Uuid, &LoreEntry> = entries.iter().map(|e| (e.id, e)).collect();
    let mut groups = Vec::new();
    for source in &entries {
        let targets = world.for_source(source.id, &source.content);
        let found = first_mentions(&source.content, &targets);
        if found.is_empty() {
            continue;
        }
        let mut proposals: Vec<LoreLinkProposal> = found
            .into_iter()
            .filter_map(|(target, range)| {
                Some(LoreLinkProposal {
                    target: GraphQLLoreEntry::from((*by_id.get(&target)?).clone()),
                    target_id: target,
                    words: source.content[range.0..range.1].to_owned(),
                    sentence: sentence_around(&source.content, range),
                })
            })
            .collect();
        proposals.sort_by_key(|p| p.words.to_lowercase());
        groups.push(LoreLinkProposalGroup {
            source_entry: GraphQLLoreEntry::from(source.clone()),
            expected_revision_id: source.current_revision_id,
            proposals,
        });
    }
    Ok(groups)
}

/// Testable core of `applyLoreLinkProposals` (FR-009, FR-010). Returns, per
/// decision, what happened, and the entries it changed.
pub async fn apply_lore_link_proposals_impl(
    state: &AppState,
    viewer: Viewer,
    world_id: Uuid,
    decisions: Vec<LoreProposalDecision>,
) -> GraphQLResult<(Vec<LoreProposalResult>, Vec<Uuid>)> {
    {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
        if !viewer.runs_world_pg(&mut conn, world_id).await {
            return Err(forbidden());
        }
        refuse_if_paused_pg(&mut conn, world_id)
            .await
            .map_err(Error::from)?;
    }
    let mut results = Vec::with_capacity(decisions.len());
    let mut changed = Vec::new();
    for decision in decisions {
        let source_id = decision.source_entry_id;
        // Refusals first, and for a changed entry too (R5); the text worked
        // out on the same connection, released before the save takes one.
        let linked = {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(database)?;
            let entry = crate::graphql::mutations_lore::load_lore_entry_pg(&mut conn, source_id)
                .await
                .map_err(database)?
                .filter(|e| e.world_id == world_id)
                .ok_or_else(|| Error::new("lore entry not found"))?;
            let now = chrono::Utc::now();
            for target in &decision.reject_target_ids {
                sqlx::query!(
                    "INSERT INTO world_lore_link_refusals
                         (source_lore_entry_id, target_lore_entry_id, created_by, created_at)
                     SELECT $1, e.id, $3, $4 FROM world_lore_entries e
                     WHERE e.id = $2 AND e.world_id = $5
                     ON CONFLICT DO NOTHING",
                    source_id,
                    target,
                    viewer.user_id,
                    now,
                    world_id,
                )
                .execute(&mut *conn)
                .await
                .map_err(database)?;
            }
            if decision.accept_target_ids.is_empty() {
                None
            } else if entry.current_revision_id != decision.expected_revision_id {
                Some(Err(()))
            } else {
                let world = WorldTargets::load(&mut conn, world_id)
                    .await
                    .map_err(database)?;
                let accepted: HashSet<Uuid> = decision.accept_target_ids.iter().copied().collect();
                let targets: Vec<(Uuid, Vec<String>)> = world
                    .for_source(source_id, &entry.content)
                    .into_iter()
                    .filter(|(id, _)| accepted.contains(id))
                    .collect();
                let (text, made) = link_text(&entry.content, &targets);
                Some(Ok((text, made.len())))
            }
        };
        let outcome = match linked {
            None | Some(Ok((_, 0))) => (LoreProposalOutcome::NothingToDo, 0),
            Some(Err(())) => (LoreProposalOutcome::ChangedSince, 0),
            Some(Ok((text, count))) => {
                let saved = crate::graphql::mutations_lore::update_lore_entry_linking(
                    state,
                    viewer.user_id,
                    viewer.is_admin,
                    UpdateLoreEntryInput {
                        lore_entry_id: source_id,
                        title: None,
                        content: Some(text),
                        expected_current_revision_id: decision.expected_revision_id,
                    },
                    false,
                )
                .await;
                match saved {
                    Ok(_) => {
                        changed.push(source_id);
                        (LoreProposalOutcome::Linked, count as i32)
                    }
                    Err(LoreWriteError::Conflict) => (LoreProposalOutcome::ChangedSince, 0),
                    Err(e) => return Err(to_graphql_error(e)),
                }
            }
        };
        results.push(LoreProposalResult {
            source_entry_id: source_id,
            outcome: outcome.0,
            linked: outcome.1,
        });
    }
    Ok((results, changed))
}

#[derive(Default)]
pub struct LoreLinkProposalsQuery;

#[Object]
impl LoreLinkProposalsQuery {
    /// Every link linking as you write would make in this world, grouped by
    /// the entry that would gain it. Whoever runs the world.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn lore_link_proposals(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<LoreLinkProposalGroup>> {
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        lore_link_proposals_impl(app_state(ctx)?, viewer, world_id).await
    }
}

#[derive(Default)]
pub struct LoreLinkProposalsMutation;

#[Object]
impl LoreLinkProposalsMutation {
    /// Accept or reject proposals: one revision per entry that gains links,
    /// none for an entry saved since (CHANGED_SINCE); a rejected link is
    /// never proposed again. Whoever runs the world.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn apply_lore_link_proposals(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        decisions: Vec<LoreProposalDecision>,
    ) -> GraphQLResult<Vec<LoreProposalResult>> {
        authenticated_user(ctx)?;
        let since = chrono::Utc::now().naive_utc();
        let state = app_state(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let (results, changed) =
            apply_lore_link_proposals_impl(state, viewer, world_id, decisions).await?;
        crate::lore_events::mark_assistant_lore_writes(ctx, state, world_id, &changed, since).await;
        Ok(results)
    }
}

#[cfg(test)]
#[path = "lore_link_proposals_tests.rs"]
mod tests;
