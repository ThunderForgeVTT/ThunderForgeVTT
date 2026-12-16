//! Spec 105 US4 (FR-019 to FR-021): what the Game Master shows players.
//!
//! `reveal` shows an NPC or a lore entry to the party (every player's
//! character, including ones claimed later) or to chosen characters, for a
//! secret. `withdrawReveal` takes one back. `shownTo` on an entry or an
//! actor lists its reveals for whoever runs the world, and nothing for
//! anyone else. `actorKnowledge` is what one character has been shown.
//!
//! Whether a reveal is enough to see the thing is decided where it always
//! was, by `npc_visibility` and `lore_visibility`; this module only writes
//! and reads the reveals themselves.

use std::collections::HashSet;

use async_graphql::{Context, Enum, Error, ErrorExtensions, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use sqlx::pool::PoolConnection;
use sqlx::{Connection as _, Postgres};
use uuid::Uuid;

use crate::auth::npc_visibility::held_in_world_pg;
use crate::auth::reveals::RevealTarget;
use crate::auth::viewer::viewer_for;
use crate::auth::world_membership::is_dm_of_world;
use crate::graphql::types::GraphQLLoreEntry;
use crate::graphql::{GraphQLWorldActor, app_state, authenticated_user};
use crate::models::{LoreEntry, WorldActor};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::schema::{world_actors, world_lore_entries, world_reveals};
use crate::state::AppState;

/// The kinds of thing that can be shown, as the API names them.
#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[graphql(name = "RevealTarget")]
pub enum GraphQLRevealTarget {
    Actor,
    LoreEntry,
    /// Spec 106: an objective.
    Objective,
    /// Spec 106: one sub-task of an objective.
    ObjectiveTask,
}

impl From<GraphQLRevealTarget> for RevealTarget {
    fn from(target: GraphQLRevealTarget) -> Self {
        match target {
            GraphQLRevealTarget::Actor => RevealTarget::Actor,
            GraphQLRevealTarget::LoreEntry => RevealTarget::LoreEntry,
            GraphQLRevealTarget::Objective => RevealTarget::Objective,
            GraphQLRevealTarget::ObjectiveTask => RevealTarget::ObjectiveTask,
        }
    }
}

/// One thing shown to the party (`to_actor` absent) or to one character.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "Reveal", complex)]
pub struct GraphQLReveal {
    pub id: Uuid,
    pub target_kind: GraphQLRevealTarget,
    pub target_id: Uuid,
    /// The character it was shown to, or none for the whole party.
    pub to_actor_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[async_graphql::ComplexObject]
impl GraphQLReveal {
    /// The character's name, for the chips the Game Master withdraws from.
    async fn to_actor_label(&self, ctx: &Context<'_>) -> GraphQLResult<Option<String>> {
        let Some(actor_id) = self.to_actor_id else {
            return Ok(None);
        };
        let state = app_state(ctx)?;
        let mut conn = connection(state).await?;
        sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", actor_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| Error::new(format!("Failed to load the character: {e}")))
    }
}

type RevealRow = (
    Uuid,
    String,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    DateTime<Utc>,
);

fn reveal_from_row(row: RevealRow) -> Option<GraphQLReveal> {
    let (id, kind, actor, lore, objective, task, to_actor_id, created_at) = row;
    let (target_kind, target_id) = match kind.as_str() {
        "actor" => (GraphQLRevealTarget::Actor, actor?),
        "lore_entry" => (GraphQLRevealTarget::LoreEntry, lore?),
        "objective" => (GraphQLRevealTarget::Objective, objective?),
        "objective_task" => (GraphQLRevealTarget::ObjectiveTask, task?),
        _ => return None,
    };
    Some(GraphQLReveal {
        id,
        target_kind,
        target_id,
        to_actor_id,
        created_at,
    })
}

/// Every reveal of one target, the party's first.
pub fn reveals_of_sync(
    conn: &mut PgConnection,
    target: RevealTarget,
    target_id: Uuid,
) -> QueryResult<Vec<GraphQLReveal>> {
    let query = world_reveals::table
        // Spec 108: secrets' reveals are listed by their own tools.
        .filter(world_reveals::target_kind.ne(crate::auth::reveals::LORE_SECRET))
        .select((
            world_reveals::id,
            world_reveals::target_kind,
            world_reveals::target_actor_id,
            world_reveals::target_lore_entry_id,
            world_reveals::target_objective_id,
            world_reveals::target_objective_task_id,
            world_reveals::to_actor_id,
            world_reveals::created_at,
        ))
        .order((
            world_reveals::to_actor_id.is_not_null(),
            world_reveals::created_at,
        ))
        .into_boxed();
    let query = match target {
        RevealTarget::Actor => query.filter(world_reveals::target_actor_id.eq(target_id)),
        RevealTarget::LoreEntry => query.filter(world_reveals::target_lore_entry_id.eq(target_id)),
        RevealTarget::Objective => query.filter(world_reveals::target_objective_id.eq(target_id)),
        RevealTarget::ObjectiveTask => {
            query.filter(world_reveals::target_objective_task_id.eq(target_id))
        }
    };
    Ok(query
        .load::<RevealRow>(conn)?
        .into_iter()
        .filter_map(reveal_from_row)
        .collect())
}

/// Why a reveal could not be made, in words for the Game Master.
#[derive(Debug, PartialEq, Eq)]
pub enum RevealRefusal {
    /// The NPC or entry is not in this world.
    NoSuchTarget,
    /// Only a non-player character can be shown; a player's own is theirs.
    NotAnNpc,
    /// A recipient is not a player's character in this world.
    NoSuchCharacter,
}

impl RevealRefusal {
    pub fn message(&self) -> &'static str {
        match self {
            RevealRefusal::NoSuchTarget => "That is not in this world",
            RevealRefusal::NotAnNpc => "Only a non-player character can be shown",
            RevealRefusal::NoSuchCharacter => "Show it to characters of this world's players",
        }
    }
}

/// Shows `target_id` to the party (`to_actor_ids` empty) or to each listed
/// character. Showing what was already shown changes nothing. Returns every
/// reveal of the target afterwards.
pub fn reveal_sync(
    conn: &mut PgConnection,
    world_id: Uuid,
    created_by: Uuid,
    target: RevealTarget,
    target_id: Uuid,
    to_actor_ids: &[Uuid],
) -> QueryResult<Result<Vec<GraphQLReveal>, RevealRefusal>> {
    match target {
        RevealTarget::Actor => {
            let found: Option<bool> = world_actors::table
                .filter(world_actors::id.eq(target_id))
                .filter(world_actors::world_id.eq(world_id))
                .select(world_actors::is_npc)
                .first(conn)
                .optional()?;
            match found {
                None => return Ok(Err(RevealRefusal::NoSuchTarget)),
                Some(false) => return Ok(Err(RevealRefusal::NotAnNpc)),
                Some(true) => {}
            }
        }
        RevealTarget::LoreEntry => {
            let found = diesel::select(diesel::dsl::exists(
                world_lore_entries::table
                    .filter(world_lore_entries::id.eq(target_id))
                    .filter(world_lore_entries::world_id.eq(world_id)),
            ))
            .get_result::<bool>(conn)?;
            if !found {
                return Ok(Err(RevealRefusal::NoSuchTarget));
            }
        }
        RevealTarget::Objective | RevealTarget::ObjectiveTask => {
            if crate::objectives::store::target_in_world(conn, target, target_id, world_id)?
                .is_none()
            {
                return Ok(Err(RevealRefusal::NoSuchTarget));
            }
        }
    }

    let recipients: HashSet<Uuid> = to_actor_ids.iter().copied().collect();
    if !recipients.is_empty() {
        let characters: i64 = world_actors::table
            .filter(world_actors::id.eq_any(recipients.iter().copied().collect::<Vec<_>>()))
            .filter(world_actors::world_id.eq(world_id))
            .filter(world_actors::is_npc.eq(false))
            .count()
            .get_result(conn)?;
        if characters != recipients.len() as i64 {
            return Ok(Err(RevealRefusal::NoSuchCharacter));
        }
    }

    let (actor, lore, objective, task) = match target {
        RevealTarget::Actor => (Some(target_id), None, None, None),
        RevealTarget::LoreEntry => (None, Some(target_id), None, None),
        RevealTarget::Objective => (None, None, Some(target_id), None),
        RevealTarget::ObjectiveTask => (None, None, None, Some(target_id)),
    };
    let to: Vec<Option<Uuid>> = if recipients.is_empty() {
        vec![None]
    } else {
        recipients.into_iter().map(Some).collect()
    };
    let shown_to = to.clone();
    let rows: Vec<_> = to
        .into_iter()
        .map(|to_actor| {
            (
                world_reveals::id.eq(Uuid::now_v7()),
                world_reveals::world_id.eq(world_id),
                world_reveals::target_kind.eq(target.as_db_str()),
                world_reveals::target_actor_id.eq(actor),
                world_reveals::target_lore_entry_id.eq(lore),
                world_reveals::target_objective_id.eq(objective),
                world_reveals::target_objective_task_id.eq(task),
                world_reveals::to_actor_id.eq(to_actor),
                world_reveals::created_by.eq(created_by),
            )
        })
        .collect();
    let added = diesel::insert_into(world_reveals::table)
        .values(rows)
        .on_conflict_do_nothing()
        .execute(conn)?;
    if added > 0
        && matches!(
            target,
            RevealTarget::Objective | RevealTarget::ObjectiveTask
        )
    {
        crate::objectives::log::record_reveal(
            conn,
            world_id,
            created_by,
            target,
            target_id,
            &shown_to,
            crate::objectives::log::Action::Shown,
        )?;
    }
    Ok(Ok(reveals_of_sync(conn, target, target_id)?))
}

/// [`reveals_of_sync`] through sqlx (spec 109): the same rows, the party's
/// first. The target's column is chosen by the target kind, so the query is
/// built rather than written out four times.
pub async fn reveals_of(
    conn: &mut sqlx::PgConnection,
    target: RevealTarget,
    target_id: Uuid,
) -> Result<Vec<GraphQLReveal>, sqlx::Error> {
    let column = match target {
        RevealTarget::Actor => "target_actor_id",
        RevealTarget::LoreEntry => "target_lore_entry_id",
        RevealTarget::Objective => "target_objective_id",
        RevealTarget::ObjectiveTask => "target_objective_task_id",
    };
    let mut query = sqlx::QueryBuilder::<sqlx::Postgres>::new(
        "SELECT id, target_kind, target_actor_id, target_lore_entry_id, target_objective_id, \
         target_objective_task_id, to_actor_id, created_at FROM world_reveals \
         WHERE target_kind <> ",
    );
    // Spec 108: secrets' reveals are listed by their own tools.
    query.push_bind(crate::auth::reveals::LORE_SECRET);
    query.push(" AND ");
    query.push(column);
    query.push(" = ");
    query.push_bind(target_id);
    query.push(" ORDER BY to_actor_id IS NOT NULL, created_at");
    Ok(query
        .build_query_as::<RevealRow>()
        .fetch_all(conn)
        .await?
        .into_iter()
        .filter_map(reveal_from_row)
        .collect())
}

/// [`reveal_sync`] through sqlx (spec 109): the same checks, the same rows
/// and the same refusals, on the caller's connection.
///
/// The Diesel version writes every recipient's row in one multi-row insert;
/// this writes them one statement each, every one `ON CONFLICT DO NOTHING`,
/// and adds up what was written.
pub async fn reveal(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    created_by: Uuid,
    target: RevealTarget,
    target_id: Uuid,
    to_actor_ids: &[Uuid],
) -> Result<Result<Vec<GraphQLReveal>, RevealRefusal>, sqlx::Error> {
    match target {
        RevealTarget::Actor => {
            let found = sqlx::query_scalar!(
                "SELECT is_npc FROM world_actors WHERE id = $1 AND world_id = $2",
                target_id,
                world_id,
            )
            .fetch_optional(&mut *conn)
            .await?;
            match found {
                None => return Ok(Err(RevealRefusal::NoSuchTarget)),
                Some(false) => return Ok(Err(RevealRefusal::NotAnNpc)),
                Some(true) => {}
            }
        }
        RevealTarget::LoreEntry => {
            let found = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                       SELECT 1 FROM world_lore_entries WHERE id = $1 AND world_id = $2
                   ) AS "found!""#,
                target_id,
                world_id,
            )
            .fetch_one(&mut *conn)
            .await?;
            if !found {
                return Ok(Err(RevealRefusal::NoSuchTarget));
            }
        }
        RevealTarget::Objective | RevealTarget::ObjectiveTask => {
            if crate::objectives::store::target_in_world_pg(&mut *conn, target, target_id, world_id)
                .await?
                .is_none()
            {
                return Ok(Err(RevealRefusal::NoSuchTarget));
            }
        }
    }

    let recipients: HashSet<Uuid> = to_actor_ids.iter().copied().collect();
    if !recipients.is_empty() {
        let ids: Vec<Uuid> = recipients.iter().copied().collect();
        let characters = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_actors
               WHERE id = ANY($1) AND world_id = $2 AND is_npc = false"#,
            &ids[..],
            world_id,
        )
        .fetch_one(&mut *conn)
        .await?;
        if characters != recipients.len() as i64 {
            return Ok(Err(RevealRefusal::NoSuchCharacter));
        }
    }

    let (actor, lore, objective, task) = match target {
        RevealTarget::Actor => (Some(target_id), None, None, None),
        RevealTarget::LoreEntry => (None, Some(target_id), None, None),
        RevealTarget::Objective => (None, None, Some(target_id), None),
        RevealTarget::ObjectiveTask => (None, None, None, Some(target_id)),
    };
    let to: Vec<Option<Uuid>> = if recipients.is_empty() {
        vec![None]
    } else {
        recipients.into_iter().map(Some).collect()
    };
    let mut added = 0;
    for to_actor in &to {
        added += sqlx::query!(
            "INSERT INTO world_reveals (id, world_id, target_kind, target_actor_id,
                 target_lore_entry_id, target_objective_id, target_objective_task_id,
                 to_actor_id, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT DO NOTHING",
            Uuid::now_v7(),
            world_id,
            target.as_db_str(),
            actor,
            lore,
            objective,
            task,
            *to_actor,
            created_by,
        )
        .execute(&mut *conn)
        .await?
        .rows_affected();
    }
    if added > 0
        && matches!(
            target,
            RevealTarget::Objective | RevealTarget::ObjectiveTask
        )
    {
        crate::objectives::log::record_reveal_pg(
            &mut *conn,
            world_id,
            created_by,
            target,
            target_id,
            &to,
            crate::objectives::log::Action::Shown,
        )
        .await?;
    }
    Ok(Ok(reveals_of(conn, target, target_id).await?))
}

/// What one character has been shown: by the party's reveals and its own.
pub struct Knowledge {
    pub met: Vec<WorldActor>,
    pub knows: Vec<LoreEntry>,
    /// The ones shown to this character alone, not to the party.
    pub secret_ids: Vec<Uuid>,
}

pub async fn knowledge(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    actor_id: Uuid,
) -> Result<Knowledge, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT target_actor_id, target_lore_entry_id, to_actor_id
         FROM world_reveals
         WHERE world_id = $1
           AND target_kind <> $2
           AND (to_actor_id IS NULL OR to_actor_id = $3)",
        world_id,
        // Spec 108: a secret shown is not its entry known.
        crate::auth::reveals::LORE_SECRET,
        actor_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut to_party = HashSet::new();
    let mut to_this = HashSet::new();
    let mut actors = HashSet::new();
    let mut entries = HashSet::new();
    for row in rows {
        let (actor, lore, to) = (
            row.target_actor_id,
            row.target_lore_entry_id,
            row.to_actor_id,
        );
        let Some(target) = actor.or(lore) else {
            continue;
        };
        if actor.is_some() {
            actors.insert(target);
        } else {
            entries.insert(target);
        }
        if to.is_some() {
            to_this.insert(target);
        } else {
            to_party.insert(target);
        }
    }

    let actor_ids: Vec<Uuid> = actors.into_iter().collect();
    let mut met: Vec<WorldActor> = sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label, created_by,
                  owned_by, is_public, is_npc, created_at, updated_at, description,
                  available_for_claim, is_unique, visible_to_players, art_locked,
                  origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_actors WHERE id = ANY($1)"#,
        &actor_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    met.sort_by_key(|a| a.label.to_lowercase());
    let entry_ids: Vec<Uuid> = entries.into_iter().collect();
    let mut knows: Vec<LoreEntry> = sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE id = ANY($1)",
        &entry_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    knows.sort_by_key(|e| e.title.to_lowercase());
    let mut secret_ids: Vec<Uuid> = to_this.difference(&to_party).copied().collect();
    secret_ids.sort();
    Ok(Knowledge {
        met,
        knows,
        secret_ids,
    })
}

async fn connection(state: &AppState) -> GraphQLResult<PoolConnection<Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

fn only_the_gm() -> Error {
    Error::new("Only the Game Master decides what players have been shown")
        .extend_with(|_, ext| ext.set("code", "FORBIDDEN"))
}

/// `shownTo` for an entry or an actor: its reveals for whoever runs the
/// world, and nothing for anyone else.
pub async fn shown_to(
    ctx: &Context<'_>,
    world_id: Uuid,
    target: RevealTarget,
    target_id: Uuid,
) -> GraphQLResult<Vec<GraphQLReveal>> {
    let state = app_state(ctx)?;
    let viewer = viewer_for(ctx, world_id).await?;
    let mut conn = connection(state).await?;
    if !viewer.runs_world_pg(&mut conn, world_id).await {
        return Ok(Vec::new());
    }
    reveals_of(&mut conn, target, target_id)
        .await
        .map_err(|e| Error::new(format!("Failed to load reveals: {e}")))
}

#[derive(SimpleObject)]
#[graphql(name = "ActorKnowledge")]
pub struct GraphQLActorKnowledge {
    pub met: Vec<GraphQLWorldActor>,
    pub knows: Vec<GraphQLLoreEntry>,
    pub secret_ids: Vec<Uuid>,
}

#[derive(Default)]
pub struct RevealsQuery;

#[async_graphql::Object]
impl RevealsQuery {
    /// Spec 105 (FR-021): what one character has been shown. For the player
    /// who holds it, or whoever runs the world.
    async fn actor_knowledge(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        actor_id: Uuid,
    ) -> GraphQLResult<GraphQLActorKnowledge> {
        let state = app_state(ctx)?;
        let viewer = viewer_for(ctx, world_id).await?;
        let knowledge = {
            let mut conn = connection(state).await?;
            let in_world = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                     SELECT 1 FROM world_actors WHERE id = $1 AND world_id = $2
                   ) AS "found!""#,
                actor_id,
                world_id,
            )
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| Error::new(format!("Failed to load the character: {e}")))?;
            let allowed = in_world
                && (viewer.runs_world_pg(&mut conn, world_id).await
                    || held_in_world_pg(&mut conn, viewer.user_id, world_id)
                        .await
                        .map_err(|e| Error::new(format!("Failed to load characters: {e}")))?
                        .contains(&actor_id));
            if !allowed {
                return Err(Error::new("Character not found"));
            }
            knowledge(&mut conn, world_id, actor_id)
                .await
                .map_err(|e| Error::new(format!("Failed to load what was shown: {e}")))?
        };
        let met = crate::moderation::filter_visible(state, "world_actor", knowledge.met, |a| a.id)
            .await?;
        let knows =
            crate::moderation::filter_visible(state, "world_lore_entry", knowledge.knows, |e| e.id)
                .await?;
        Ok(GraphQLActorKnowledge {
            met: met.into_iter().map(GraphQLWorldActor::from).collect(),
            knows: knows.into_iter().map(GraphQLLoreEntry::from).collect(),
            secret_ids: knowledge.secret_ids,
        })
    }
}

#[derive(Default)]
pub struct RevealsMutation;

#[async_graphql::Object]
impl RevealsMutation {
    /// Spec 105 (FR-019, FR-020): show an NPC or a lore entry to the party,
    /// or, with `toActorIds`, to those characters only.
    async fn reveal(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        target: GraphQLRevealTarget,
        target_id: Uuid,
        to_actor_ids: Option<Vec<Uuid>>,
    ) -> GraphQLResult<Vec<GraphQLReveal>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        if !is_dm_of_world(state, user.user_id, user.is_admin, world_id).await? {
            return Err(only_the_gm());
        }
        let created_by = user.user_id;
        let to = to_actor_ids.unwrap_or_default();
        let mut conn = connection(state).await?;
        refuse_if_paused_pg(&mut conn, world_id)
            .await
            .map_err(Error::from)?;
        reveal(
            &mut conn,
            world_id,
            created_by,
            target.into(),
            target_id,
            &to,
        )
        .await
        .map_err(|e| Error::new(format!("Failed to show it: {e}")))?
        .map_err(|refusal| Error::new(refusal.message()))
    }

    /// Spec 105 (FR-019): take back one thing shown. True when it was there.
    async fn withdraw_reveal(&self, ctx: &Context<'_>, reveal_id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = connection(state).await?;
        let world_id = sqlx::query_scalar!(
            "SELECT world_id FROM world_reveals WHERE id = $1",
            reveal_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| Error::new(format!("Failed to load the reveal: {e}")))?;
        let Some(world_id) = world_id else {
            return Ok(false);
        };
        if !is_dm_of_world(state, user.user_id, user.is_admin, world_id).await? {
            return Err(only_the_gm());
        }
        let by = user.user_id;
        refuse_if_paused_pg(&mut conn, world_id)
            .await
            .map_err(Error::from)?;
        withdraw_pg(&mut conn, world_id, by, reveal_id)
            .await
            .map_err(|e| Error::new(format!("Failed to withdraw it: {e}")))
    }
}

/// Deletes one reveal; for an objective or a sub-task, logs the withdrawal
/// (spec 106 FR-026). True when it was there.
pub fn withdraw_sync(
    conn: &mut PgConnection,
    world_id: Uuid,
    by: Uuid,
    reveal_id: Uuid,
) -> QueryResult<bool> {
    conn.transaction(|conn| {
        let row = world_reveals::table
            .find(reveal_id)
            .select((
                world_reveals::target_objective_id,
                world_reveals::target_objective_task_id,
                world_reveals::to_actor_id,
            ))
            .first::<(Option<Uuid>, Option<Uuid>, Option<Uuid>)>(conn)
            .optional()?;
        let Some((objective, task, to)) = row else {
            return Ok(false);
        };
        // Spec 108 (FR-027): a secret's withdrawal is recorded however it
        // is taken back.
        crate::graphql::lore_secrets::log_secret_withdrawal(conn, by, reveal_id)?;
        diesel::delete(world_reveals::table.find(reveal_id)).execute(conn)?;
        let target = match (objective, task) {
            (Some(id), _) => Some((RevealTarget::Objective, id)),
            (_, Some(id)) => Some((RevealTarget::ObjectiveTask, id)),
            _ => None,
        };
        if let Some((target, id)) = target {
            crate::objectives::log::record_reveal(
                conn,
                world_id,
                by,
                target,
                id,
                &[to],
                crate::objectives::log::Action::Withdrawn,
            )?;
        }
        Ok(true)
    })
}

/// [`withdraw_sync`] through sqlx (spec 109): the same statements in one
/// transaction.
pub async fn withdraw_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    by: Uuid,
    reveal_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let mut tx = conn.begin().await?;
    let row = sqlx::query!(
        "SELECT target_objective_id, target_objective_task_id, to_actor_id
         FROM world_reveals WHERE id = $1",
        reveal_id
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    // Spec 108 (FR-027): a secret's withdrawal is recorded however it
    // is taken back.
    crate::graphql::lore_secrets::log_secret_withdrawal_pg(&mut tx, by, reveal_id).await?;
    sqlx::query!("DELETE FROM world_reveals WHERE id = $1", reveal_id)
        .execute(&mut *tx)
        .await?;
    let target = match (row.target_objective_id, row.target_objective_task_id) {
        (Some(id), _) => Some((RevealTarget::Objective, id)),
        (_, Some(id)) => Some((RevealTarget::ObjectiveTask, id)),
        _ => None,
    };
    if let Some((target, id)) = target {
        crate::objectives::log::record_reveal_pg(
            &mut tx,
            world_id,
            by,
            target,
            id,
            &[row.to_actor_id],
            crate::objectives::log::Action::Withdrawn,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
#[path = "reveals_tests.rs"]
mod tests;
