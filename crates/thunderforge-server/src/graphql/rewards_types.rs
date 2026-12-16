//! The API's shape of spec 106's rewards (contracts/graphql.md §Rewards),
//! each built for one reader: a player sees planned rewards only once
//! marked known and while not yet granted, and grants only through their
//! own characters' receipts.

use async_graphql::{Enum, InputObject, SimpleObject};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::graphql::objectives_types::View;
use crate::objectives::grant::{Granted, Share};
use crate::objectives::manifest::RewardUnitKind;
use crate::objectives::models::{Grant, PlannedReward, Receipt};
use crate::objectives::rewards::{self, Kind, RewardDraft};
use crate::schema::{users, world_reward_grants, world_reward_receipts};

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[graphql(name = "RewardKind")]
pub enum GraphQLRewardKind {
    Item,
    Currency,
    Advancement,
    Boon,
    Text,
}

impl From<GraphQLRewardKind> for Kind {
    fn from(kind: GraphQLRewardKind) -> Self {
        match kind {
            GraphQLRewardKind::Item => Kind::Item,
            GraphQLRewardKind::Currency => Kind::Currency,
            GraphQLRewardKind::Advancement => Kind::Advancement,
            GraphQLRewardKind::Boon => Kind::Boon,
            GraphQLRewardKind::Text => Kind::Text,
        }
    }
}

impl GraphQLRewardKind {
    fn from_db(value: &str) -> Self {
        match Kind::from_db(value) {
            Some(Kind::Item) => GraphQLRewardKind::Item,
            Some(Kind::Currency) => GraphQLRewardKind::Currency,
            Some(Kind::Advancement) => GraphQLRewardKind::Advancement,
            Some(Kind::Boon) => GraphQLRewardKind::Boon,
            _ => GraphQLRewardKind::Text,
        }
    }
}

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[graphql(name = "RewardShare")]
pub enum GraphQLRewardShare {
    Each,
    Shared,
}

impl From<GraphQLRewardShare> for Share {
    fn from(share: GraphQLRewardShare) -> Self {
        match share {
            GraphQLRewardShare::Each => Share::Each,
            GraphQLRewardShare::Shared => Share::Shared,
        }
    }
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "RewardUnit")]
pub struct GraphQLRewardUnit {
    pub id: String,
    pub label: String,
    pub short: Option<String>,
    pub kind: GraphQLRewardKind,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "PlannedReward")]
pub struct GraphQLPlannedReward {
    pub id: Uuid,
    pub objective_id: Uuid,
    pub task_id: Option<Uuid>,
    pub kind: GraphQLRewardKind,
    pub item_id: Option<Uuid>,
    pub item_name: Option<String>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub unit_label: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub known: bool,
    /// A grant of it stands (not revoked).
    pub granted: bool,
    pub position: i32,
}

#[derive(InputObject, Debug, Clone)]
pub struct PlannedRewardInput {
    pub task_id: Option<Uuid>,
    pub kind: GraphQLRewardKind,
    pub item_id: Option<Uuid>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub known: Option<bool>,
}

impl From<PlannedRewardInput> for RewardDraft {
    fn from(input: PlannedRewardInput) -> Self {
        RewardDraft {
            task_id: input.task_id,
            kind: input.kind.into(),
            item_id: input.item_id,
            amount: input.amount,
            unit: input.unit,
            title: input.title,
            body: input.body,
            known: input.known.unwrap_or(false),
        }
    }
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "RewardReceipt")]
pub struct GraphQLRewardReceipt {
    pub actor_id: Uuid,
    pub actor_label: String,
    pub amount: i32,
    pub taken_back: i32,
    pub shortfall: i32,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "RewardGrant")]
pub struct GraphQLRewardGrant {
    pub id: Uuid,
    /// Null when the reader may not see the objective, or it is gone.
    pub objective_id: Option<Uuid>,
    pub objective_title: Option<String>,
    pub task_id: Option<Uuid>,
    pub planned_reward_id: Option<Uuid>,
    pub kind: GraphQLRewardKind,
    pub item_id: Option<Uuid>,
    pub item_name: Option<String>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub unit_label: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub share: GraphQLRewardShare,
    pub granted_at: DateTime<Utc>,
    pub granted_by_name: String,
    pub revoked_at: Option<DateTime<Utc>>,
    /// A player sees their own characters'.
    pub receipts: Vec<GraphQLRewardReceipt>,
}

#[derive(InputObject, Debug, Clone)]
pub struct GrantRewardInput {
    pub world_id: Uuid,
    pub planned_reward_id: Option<Uuid>,
    pub objective_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub kind: Option<GraphQLRewardKind>,
    pub item_id: Option<Uuid>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    /// In the order the split follows.
    pub actor_ids: Vec<Uuid>,
    pub share: Option<GraphQLRewardShare>,
}

/// The units the world's system declares, currencies first.
pub fn units_view(view: &View) -> Vec<GraphQLRewardUnit> {
    view.units
        .units()
        .map(|(kind, unit)| GraphQLRewardUnit {
            id: unit.id.clone(),
            label: unit.label.clone(),
            short: unit.short.clone(),
            kind: match kind {
                RewardUnitKind::Currency => GraphQLRewardKind::Currency,
                RewardUnitKind::Advancement => GraphQLRewardKind::Advancement,
            },
        })
        .collect()
}

fn unit_label(view: &View, unit: &Option<String>) -> Option<String> {
    unit.as_deref()
        .and_then(|u| view.units.unit(u))
        .map(|(_, d)| d.label.clone())
}

/// The planned rewards of `objective_id` the reader may see. `task_ids` are
/// the steps they see; a reward on any other step is not theirs to read.
pub fn planned_view(
    conn: &mut PgConnection,
    view: &View,
    objective_id: Uuid,
    task_ids: &[Uuid],
) -> QueryResult<Vec<GraphQLPlannedReward>> {
    let rows = rewards::of_objectives(conn, &[objective_id])?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let standing: Vec<Option<Uuid>> = world_reward_grants::table
        .filter(world_reward_grants::planned_reward_id.eq_any(&ids))
        .filter(world_reward_grants::revoked_at.is_null())
        .select(world_reward_grants::planned_reward_id)
        .load(conn)?;
    let gm = view.runs_world();
    Ok(rows
        .into_iter()
        .map(|r: PlannedReward| {
            let granted = standing.contains(&Some(r.id));
            (r, granted)
        })
        .filter(|(r, granted)| {
            gm || (r.known && !granted && r.task_id.is_none_or(|t| task_ids.contains(&t)))
        })
        .map(|(r, granted)| GraphQLPlannedReward {
            id: r.id,
            objective_id: r.objective_id,
            task_id: r.task_id,
            kind: GraphQLRewardKind::from_db(&r.kind),
            item_id: r.item_id,
            item_name: r.item_name,
            unit_label: unit_label(view, &r.unit),
            amount: r.amount,
            unit: r.unit,
            title: r.title,
            body: r.body,
            known: r.known,
            granted,
            position: r.position,
        })
        .collect())
}

fn receipts_view(view: &View, receipts: Vec<Receipt>) -> Vec<GraphQLRewardReceipt> {
    receipts
        .into_iter()
        .filter(|r| view.runs_world() || view.held.contains(&r.actor_id))
        .map(|r| GraphQLRewardReceipt {
            actor_id: r.actor_id,
            actor_label: r.actor_label,
            amount: r.amount,
            taken_back: r.taken_back,
            shortfall: r.shortfall,
        })
        .collect()
}

/// One grant as the reader may read it; `None` when none of its receipts
/// are theirs.
pub fn grant_view(
    conn: &mut PgConnection,
    view: &View,
    granted: Granted,
) -> QueryResult<Option<GraphQLRewardGrant>> {
    let Granted { grant, receipts } = granted;
    let receipts = receipts_view(view, receipts);
    if !view.runs_world() && receipts.is_empty() {
        return Ok(None);
    }
    let granted_by_name = users::table
        .find(grant.granted_by)
        .select(users::username)
        .first::<String>(conn)
        .optional()?
        .unwrap_or_default();
    let seen = grant
        .objective_id
        .is_some_and(|o| view.sight.sees_objective(o));
    let Grant {
        id,
        objective_id,
        objective_title,
        task_id,
        planned_reward_id,
        kind,
        item_id,
        item_name,
        amount,
        unit,
        unit_label,
        title,
        body,
        share,
        granted_at,
        revoked_at,
        ..
    } = grant;
    Ok(Some(GraphQLRewardGrant {
        id,
        objective_id: objective_id.filter(|_| seen),
        objective_title: objective_title.filter(|_| seen || view.runs_world()),
        task_id: task_id.filter(|_| seen),
        planned_reward_id,
        kind: GraphQLRewardKind::from_db(&kind),
        item_id,
        item_name,
        amount,
        unit,
        unit_label,
        title,
        body,
        share: if share == "shared" {
            GraphQLRewardShare::Shared
        } else {
            GraphQLRewardShare::Each
        },
        granted_at,
        granted_by_name,
        revoked_at,
        receipts,
    }))
}

/// The grants made for `objective_id` that the reader may read, newest first.
pub fn grants_view(
    conn: &mut PgConnection,
    view: &View,
    objective_id: Uuid,
) -> QueryResult<Vec<GraphQLRewardGrant>> {
    let ids: Vec<Uuid> = world_reward_grants::table
        .filter(world_reward_grants::objective_id.eq(objective_id))
        .order(world_reward_grants::granted_at.desc())
        .select(world_reward_grants::id)
        .load(conn)?;
    if !view.runs_world() {
        let held: Vec<Uuid> = view.held.iter().copied().collect();
        let mine: Vec<Uuid> = world_reward_receipts::table
            .filter(world_reward_receipts::grant_id.eq_any(&ids))
            .filter(world_reward_receipts::actor_id.eq_any(held))
            .select(world_reward_receipts::grant_id)
            .load(conn)?;
        if mine.is_empty() {
            return Ok(Vec::new());
        }
    }
    let mut out = Vec::new();
    for id in ids {
        let granted = crate::objectives::grant::load(conn, id)?;
        if let Some(g) = grant_view(conn, view, granted)? {
            out.push(g);
        }
    }
    Ok(out)
}

// Spec 109: the views through sqlx, beside the Diesel ones until those go.

/// [`planned_view`] through sqlx.
pub async fn planned_view_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    objective_id: Uuid,
    task_ids: &[Uuid],
) -> Result<Vec<GraphQLPlannedReward>, sqlx::Error> {
    let rows = rewards::of_objectives_pg(&mut *conn, &[objective_id]).await?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let standing: Vec<Option<Uuid>> = sqlx::query_scalar!(
        "SELECT planned_reward_id FROM world_reward_grants
         WHERE planned_reward_id = ANY($1) AND revoked_at IS NULL",
        &ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    let gm = view.runs_world();
    Ok(rows
        .into_iter()
        .map(|r: PlannedReward| {
            let granted = standing.contains(&Some(r.id));
            (r, granted)
        })
        .filter(|(r, granted)| {
            gm || (r.known && !granted && r.task_id.is_none_or(|t| task_ids.contains(&t)))
        })
        .map(|(r, granted)| GraphQLPlannedReward {
            id: r.id,
            objective_id: r.objective_id,
            task_id: r.task_id,
            kind: GraphQLRewardKind::from_db(&r.kind),
            item_id: r.item_id,
            item_name: r.item_name,
            unit_label: unit_label(view, &r.unit),
            amount: r.amount,
            unit: r.unit,
            title: r.title,
            body: r.body,
            known: r.known,
            granted,
            position: r.position,
        })
        .collect())
}

/// [`grant_view`] through sqlx: the one read it makes, the granter's name.
pub async fn grant_view_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    granted: Granted,
) -> Result<Option<GraphQLRewardGrant>, sqlx::Error> {
    if !view.runs_world()
        && !granted
            .receipts
            .iter()
            .any(|r| view.held.contains(&r.actor_id))
    {
        return Ok(None);
    }
    let granted_by_name = sqlx::query_scalar!(
        "SELECT username FROM users WHERE id = $1",
        granted.grant.granted_by
    )
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or_default();
    Ok(grant_view_named(view, granted, granted_by_name))
}

/// [`grants_view`] through sqlx.
pub async fn grants_view_pg(
    conn: &mut sqlx::PgConnection,
    view: &View,
    objective_id: Uuid,
) -> Result<Vec<GraphQLRewardGrant>, sqlx::Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM world_reward_grants WHERE objective_id = $1 ORDER BY granted_at DESC",
        objective_id
    )
    .fetch_all(&mut *conn)
    .await?;
    if !view.runs_world() {
        let held: Vec<Uuid> = view.held.iter().copied().collect();
        let mine = sqlx::query_scalar!(
            "SELECT grant_id FROM world_reward_receipts
             WHERE grant_id = ANY($1) AND actor_id = ANY($2)",
            &ids,
            &held,
        )
        .fetch_all(&mut *conn)
        .await?;
        if mine.is_empty() {
            return Ok(Vec::new());
        }
    }
    let mut out = Vec::new();
    for id in ids {
        let granted = crate::objectives::grant::load_pg(&mut *conn, id).await?;
        if let Some(g) = grant_view_pg(&mut *conn, view, granted).await? {
            out.push(g);
        }
    }
    Ok(out)
}

/// [`grant_view`] once the granter's name is read: what the reader sees.
fn grant_view_named(
    view: &View,
    granted: Granted,
    granted_by_name: String,
) -> Option<GraphQLRewardGrant> {
    let Granted { grant, receipts } = granted;
    let receipts = receipts_view(view, receipts);
    if !view.runs_world() && receipts.is_empty() {
        return None;
    }
    let seen = grant
        .objective_id
        .is_some_and(|o| view.sight.sees_objective(o));
    let Grant {
        id,
        objective_id,
        objective_title,
        task_id,
        planned_reward_id,
        kind,
        item_id,
        item_name,
        amount,
        unit,
        unit_label,
        title,
        body,
        share,
        granted_at,
        revoked_at,
        ..
    } = grant;
    Some(GraphQLRewardGrant {
        id,
        objective_id: objective_id.filter(|_| seen),
        objective_title: objective_title.filter(|_| seen || view.runs_world()),
        task_id: task_id.filter(|_| seen),
        planned_reward_id,
        kind: GraphQLRewardKind::from_db(&kind),
        item_id,
        item_name,
        amount,
        unit,
        unit_label,
        title,
        body,
        share: if share == "shared" {
            GraphQLRewardShare::Shared
        } else {
            GraphQLRewardShare::Each
        },
        granted_at,
        granted_by_name,
        revoked_at,
        receipts,
    })
}
