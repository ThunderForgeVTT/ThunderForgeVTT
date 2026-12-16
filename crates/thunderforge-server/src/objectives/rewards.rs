//! Planned rewards (spec 106 FR-018, FR-025): what an objective or one of
//! its steps may give, written ahead by the Game Master. Hidden from players
//! until granted, unless marked known. Granting is `grant.rs`.

use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

use crate::objectives::log;
use crate::objectives::manifest::SystemRewards;
use crate::objectives::models::PlannedReward;
use crate::objectives::store::{Outcome, world_of_objective};
use crate::schema::{world_items, world_objective_rewards, world_objective_tasks};

/// A reward's kind as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Item,
    Currency,
    Advancement,
    Boon,
    Text,
}

impl Kind {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Kind::Item => "item",
            Kind::Currency => "currency",
            Kind::Advancement => "advancement",
            Kind::Boon => "boon",
            Kind::Text => "text",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "item" => Kind::Item,
            "currency" => Kind::Currency,
            "advancement" => Kind::Advancement,
            "boon" => Kind::Boon,
            "text" => Kind::Text,
            _ => return None,
        })
    }

    /// Whether the kind is a number added to a character.
    pub fn counted(self) -> bool {
        matches!(self, Kind::Item | Kind::Currency | Kind::Advancement)
    }
}

/// What a reward is, planned or granted on the spot.
#[derive(Debug, Clone)]
pub struct RewardDraft {
    pub task_id: Option<Uuid>,
    pub kind: Kind,
    pub item_id: Option<Uuid>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub known: bool,
}

/// The checked fields of a reward: an item's name, a unit's label.
#[derive(Debug, Clone, Default)]
pub struct Checked {
    pub item_name: Option<String>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub unit_label: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
}

fn text(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// FR-018, FR-021: an item of this world, a unit the system declares in
/// the right list, a boon with a name, text with words. A bonus is never a
/// change to a character's other numbers (Q4 A): there is no such kind.
pub fn check(
    conn: &mut PgConnection,
    world_id: Uuid,
    units: &SystemRewards,
    kind: Kind,
    item_id: Option<Uuid>,
    amount: Option<i32>,
    unit: Option<&str>,
    title: &Option<String>,
    body: &Option<String>,
) -> Outcome<Checked> {
    let positive = |amount: Option<i32>| -> Outcome<i32> {
        match amount {
            Some(n) if n >= 1 => Ok(n),
            _ => Err("The amount must be at least 1".into()),
        }
    };
    Ok(match kind {
        Kind::Item => {
            let item = item_id.ok_or("Choose an item")?;
            let name = world_items::table
                .filter(world_items::id.eq(item))
                .filter(world_items::world_id.eq(world_id))
                .select(world_items::name)
                .first::<String>(conn)
                .optional()?
                .ok_or("That item is not in this world")?;
            Checked {
                item_name: Some(name),
                amount: Some(positive(amount)?),
                ..Default::default()
            }
        }
        Kind::Currency | Kind::Advancement => {
            let id = unit.ok_or("Choose what is granted")?;
            let (found, declared) = units
                .unit(id)
                .ok_or_else(|| format!("This world's game system declares no `{id}`"))?;
            let wanted = match kind {
                Kind::Currency => crate::objectives::manifest::RewardUnitKind::Currency,
                _ => crate::objectives::manifest::RewardUnitKind::Advancement,
            };
            if found != wanted {
                return Err(format!("`{id}` is not a {}", kind.as_db_str()).into());
            }
            Checked {
                amount: Some(positive(amount)?),
                unit: Some(declared.id.clone()),
                unit_label: Some(declared.label.clone()),
                ..Default::default()
            }
        }
        Kind::Boon => Checked {
            title: Some(text(title).ok_or("A boon needs a name")?),
            body: text(body),
            ..Default::default()
        },
        Kind::Text => Checked {
            body: Some(text(body).ok_or("Write what is given")?),
            ..Default::default()
        },
    })
}

fn check_task(conn: &mut PgConnection, objective_id: Uuid, task_id: Option<Uuid>) -> Outcome<()> {
    if let Some(task) = task_id {
        let owner = world_objective_tasks::table
            .find(task)
            .select(world_objective_tasks::objective_id)
            .first::<Uuid>(conn)
            .optional()?;
        if owner != Some(objective_id) {
            return Err("That step is not part of this objective".into());
        }
    }
    Ok(())
}

pub fn of_objectives(
    conn: &mut PgConnection,
    objective_ids: &[Uuid],
) -> QueryResult<Vec<PlannedReward>> {
    world_objective_rewards::table
        .filter(world_objective_rewards::objective_id.eq_any(objective_ids))
        .select(PlannedReward::as_select())
        .order((
            world_objective_rewards::position,
            world_objective_rewards::created_at,
        ))
        .load(conn)
}

pub fn add(
    conn: &mut PgConnection,
    units: &SystemRewards,
    objective_id: Uuid,
    by: Uuid,
    draft: RewardDraft,
) -> Outcome<Uuid> {
    conn.transaction(|conn| {
        let world_id = world_of_objective(conn, objective_id)?.ok_or("Objective not found")?;
        check_task(conn, objective_id, draft.task_id)?;
        let c = check(
            conn,
            world_id,
            units,
            draft.kind,
            draft.item_id,
            draft.amount,
            draft.unit.as_deref(),
            &draft.title,
            &draft.body,
        )?;
        let next: Option<i32> = world_objective_rewards::table
            .filter(world_objective_rewards::objective_id.eq(objective_id))
            .select(diesel::dsl::max(world_objective_rewards::position))
            .first(conn)?;
        let id = Uuid::now_v7();
        diesel::insert_into(world_objective_rewards::table)
            .values((
                world_objective_rewards::id.eq(id),
                world_objective_rewards::world_id.eq(world_id),
                world_objective_rewards::objective_id.eq(objective_id),
                world_objective_rewards::task_id.eq(draft.task_id),
                world_objective_rewards::kind.eq(draft.kind.as_db_str()),
                world_objective_rewards::item_id
                    .eq(draft.item_id.filter(|_| draft.kind == Kind::Item)),
                world_objective_rewards::item_name.eq(c.item_name),
                world_objective_rewards::amount.eq(c.amount),
                world_objective_rewards::unit.eq(c.unit),
                world_objective_rewards::title.eq(c.title),
                world_objective_rewards::body.eq(c.body),
                world_objective_rewards::known.eq(draft.known),
                world_objective_rewards::position.eq(next.map_or(0, |n| n + 1)),
                world_objective_rewards::created_by.eq(by),
                world_objective_rewards::updated_by.eq(by),
            ))
            .execute(conn)?;
        log::nudge(conn, world_id, by);
        Ok(id)
    })
}

/// The objective a planned reward belongs to, and its world.
pub fn owner(conn: &mut PgConnection, id: Uuid) -> QueryResult<Option<(Uuid, Uuid)>> {
    world_objective_rewards::table
        .find(id)
        .select((
            world_objective_rewards::world_id,
            world_objective_rewards::objective_id,
        ))
        .first(conn)
        .optional()
}

pub fn update(
    conn: &mut PgConnection,
    units: &SystemRewards,
    id: Uuid,
    by: Uuid,
    draft: RewardDraft,
) -> Outcome<Uuid> {
    conn.transaction(|conn| {
        let (world_id, objective_id) = owner(conn, id)?.ok_or("Reward not found")?;
        check_task(conn, objective_id, draft.task_id)?;
        let c = check(
            conn,
            world_id,
            units,
            draft.kind,
            draft.item_id,
            draft.amount,
            draft.unit.as_deref(),
            &draft.title,
            &draft.body,
        )?;
        diesel::update(world_objective_rewards::table.find(id))
            .set((
                world_objective_rewards::task_id.eq(draft.task_id),
                world_objective_rewards::kind.eq(draft.kind.as_db_str()),
                world_objective_rewards::item_id
                    .eq(draft.item_id.filter(|_| draft.kind == Kind::Item)),
                world_objective_rewards::item_name.eq(c.item_name),
                world_objective_rewards::amount.eq(c.amount),
                world_objective_rewards::unit.eq(c.unit),
                world_objective_rewards::title.eq(c.title),
                world_objective_rewards::body.eq(c.body),
                world_objective_rewards::known.eq(draft.known),
                world_objective_rewards::updated_by.eq(by),
                world_objective_rewards::updated_at.eq(Utc::now()),
            ))
            .execute(conn)?;
        log::nudge(conn, world_id, by);
        Ok(objective_id)
    })
}

/// Removes a planned reward. A grant of it stays, by its own record.
pub fn remove(conn: &mut PgConnection, id: Uuid, by: Uuid) -> Outcome<Uuid> {
    conn.transaction(|conn| {
        let (world_id, objective_id) = owner(conn, id)?.ok_or("Reward not found")?;
        diesel::delete(world_objective_rewards::table.find(id)).execute(conn)?;
        log::nudge(conn, world_id, by);
        Ok(objective_id)
    })
}

// Spec 109: the sqlx twins, beside the Diesel originals until those go.

/// [`check`] through sqlx.
#[allow(clippy::too_many_arguments)]
pub async fn check_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    units: &SystemRewards,
    kind: Kind,
    item_id: Option<Uuid>,
    amount: Option<i32>,
    unit: Option<&str>,
    title: &Option<String>,
    body: &Option<String>,
) -> Outcome<Checked> {
    if kind == Kind::Item {
        let positive = match amount {
            Some(n) if n >= 1 => Some(n),
            _ => None,
        };
        let item = item_id.ok_or("Choose an item")?;
        let name = sqlx::query_scalar!(
            "SELECT name FROM world_items WHERE id = $1 AND world_id = $2",
            item,
            world_id,
        )
        .fetch_optional(&mut *conn)
        .await?
        .ok_or("That item is not in this world")?;
        return Ok(Checked {
            item_name: Some(name),
            amount: Some(positive.ok_or("The amount must be at least 1")?),
            ..Default::default()
        });
    }
    // Every other kind reads nothing: the Diesel check answers it unchanged.
    check_without_db(units, kind, amount, unit, title, body)
}

/// [`check`] for the kinds that read no row.
fn check_without_db(
    units: &SystemRewards,
    kind: Kind,
    amount: Option<i32>,
    unit: Option<&str>,
    title: &Option<String>,
    body: &Option<String>,
) -> Outcome<Checked> {
    let positive = |amount: Option<i32>| -> Outcome<i32> {
        match amount {
            Some(n) if n >= 1 => Ok(n),
            _ => Err("The amount must be at least 1".into()),
        }
    };
    Ok(match kind {
        Kind::Item => unreachable!("an item is checked against its row"),
        Kind::Currency | Kind::Advancement => {
            let id = unit.ok_or("Choose what is granted")?;
            let (found, declared) = units
                .unit(id)
                .ok_or_else(|| format!("This world's game system declares no `{id}`"))?;
            let wanted = match kind {
                Kind::Currency => crate::objectives::manifest::RewardUnitKind::Currency,
                _ => crate::objectives::manifest::RewardUnitKind::Advancement,
            };
            if found != wanted {
                return Err(format!("`{id}` is not a {}", kind.as_db_str()).into());
            }
            Checked {
                amount: Some(positive(amount)?),
                unit: Some(declared.id.clone()),
                unit_label: Some(declared.label.clone()),
                ..Default::default()
            }
        }
        Kind::Boon => Checked {
            title: Some(text(title).ok_or("A boon needs a name")?),
            body: text(body),
            ..Default::default()
        },
        Kind::Text => Checked {
            body: Some(text(body).ok_or("Write what is given")?),
            ..Default::default()
        },
    })
}

async fn check_task_pg(
    conn: &mut sqlx::PgConnection,
    objective_id: Uuid,
    task_id: Option<Uuid>,
) -> Outcome<()> {
    if let Some(task) = task_id {
        let owner = sqlx::query_scalar!(
            "SELECT objective_id FROM world_objective_tasks WHERE id = $1",
            task
        )
        .fetch_optional(&mut *conn)
        .await?;
        if owner != Some(objective_id) {
            return Err("That step is not part of this objective".into());
        }
    }
    Ok(())
}

/// [`of_objectives`] through sqlx.
pub async fn of_objectives_pg(
    conn: &mut sqlx::PgConnection,
    objective_ids: &[Uuid],
) -> Result<Vec<PlannedReward>, sqlx::Error> {
    sqlx::query_as!(
        PlannedReward,
        "SELECT id, world_id, objective_id, task_id, kind, item_id, item_name, amount, unit,
                title, body, known, position, created_by, updated_by, created_at, updated_at
         FROM world_objective_rewards WHERE objective_id = ANY($1)
         ORDER BY position, created_at",
        objective_ids,
    )
    .fetch_all(conn)
    .await
}

/// [`add`] through sqlx.
pub async fn add_pg(
    conn: &mut sqlx::PgConnection,
    units: &SystemRewards,
    objective_id: Uuid,
    by: Uuid,
    draft: RewardDraft,
) -> Outcome<Uuid> {
    use sqlx::Connection as _;
    let mut tx = conn.begin().await?;
    let world_id = crate::objectives::store::world_of_objective_pg(&mut tx, objective_id)
        .await?
        .ok_or("Objective not found")?;
    check_task_pg(&mut tx, objective_id, draft.task_id).await?;
    let c = check_pg(
        &mut tx,
        world_id,
        units,
        draft.kind,
        draft.item_id,
        draft.amount,
        draft.unit.as_deref(),
        &draft.title,
        &draft.body,
    )
    .await?;
    let next = sqlx::query_scalar!(
        "SELECT MAX(position) FROM world_objective_rewards WHERE objective_id = $1",
        objective_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_objective_rewards (id, world_id, objective_id, task_id, kind,
             item_id, item_name, amount, unit, title, body, known, position, created_by,
             updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)",
        id,
        world_id,
        objective_id,
        draft.task_id,
        draft.kind.as_db_str(),
        draft.item_id.filter(|_| draft.kind == Kind::Item),
        c.item_name,
        c.amount,
        c.unit,
        c.title,
        c.body,
        draft.known,
        next.map_or(0, |n| n + 1),
        by,
    )
    .execute(&mut *tx)
    .await?;
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(id)
}

/// [`owner`] through sqlx.
pub async fn owner_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<(Uuid, Uuid)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT world_id, objective_id FROM world_objective_rewards WHERE id = $1",
        id
    )
    .fetch_optional(conn)
    .await?
    .map(|r| (r.world_id, r.objective_id)))
}

/// [`update`] through sqlx.
pub async fn update_pg(
    conn: &mut sqlx::PgConnection,
    units: &SystemRewards,
    id: Uuid,
    by: Uuid,
    draft: RewardDraft,
) -> Outcome<Uuid> {
    use sqlx::Connection as _;
    let mut tx = conn.begin().await?;
    let (world_id, objective_id) = owner_pg(&mut tx, id).await?.ok_or("Reward not found")?;
    check_task_pg(&mut tx, objective_id, draft.task_id).await?;
    let c = check_pg(
        &mut tx,
        world_id,
        units,
        draft.kind,
        draft.item_id,
        draft.amount,
        draft.unit.as_deref(),
        &draft.title,
        &draft.body,
    )
    .await?;
    sqlx::query!(
        "UPDATE world_objective_rewards SET task_id = $2, kind = $3, item_id = $4,
             item_name = $5, amount = $6, unit = $7, title = $8, body = $9, known = $10,
             updated_by = $11, updated_at = $12
         WHERE id = $1",
        id,
        draft.task_id,
        draft.kind.as_db_str(),
        draft.item_id.filter(|_| draft.kind == Kind::Item),
        c.item_name,
        c.amount,
        c.unit,
        c.title,
        c.body,
        draft.known,
        by,
        Utc::now(),
    )
    .execute(&mut *tx)
    .await?;
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(objective_id)
}

/// [`remove`] through sqlx.
pub async fn remove_pg(conn: &mut sqlx::PgConnection, id: Uuid, by: Uuid) -> Outcome<Uuid> {
    use sqlx::Connection as _;
    let mut tx = conn.begin().await?;
    let (world_id, objective_id) = owner_pg(&mut tx, id).await?.ok_or("Reward not found")?;
    sqlx::query!("DELETE FROM world_objective_rewards WHERE id = $1", id)
        .execute(&mut *tx)
        .await?;
    log::nudge_pg(&mut tx, world_id, by).await;
    tx.commit().await?;
    Ok(objective_id)
}
