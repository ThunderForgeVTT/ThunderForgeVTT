//! Spec 109: `backlinks.rs` through sqlx. The Diesel forms there stay while
//! callers outside the lore area (`types_scene`, `types_items`, the
//! objectives tests) still hold a Diesel connection.

use uuid::Uuid;

use super::{GraphQLBacklink, LinkKind, backlink};
use crate::markdown::links::{LinkReader, LinkTarget};

/// One stored link's source columns.
type SourceRow = (
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
);

/// [`super::backlinks_sync`] through sqlx.
pub async fn backlinks_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    target: LinkTarget,
    reader: &LinkReader,
) -> Result<Vec<GraphQLBacklink>, sqlx::Error> {
    let pick = |want: fn(&LinkTarget) -> Option<Uuid>| want(&target);
    // Every column but the target's is bound NULL, and `= NULL` is never
    // true, so this is the target's column alone.
    let stored = sqlx::query!(
        "SELECT source_lore_entry_id, source_actor_id, source_item_id, source_scene_id,
                source_objective_id, source_objective_task_id, secret_key
         FROM world_lore_links
         WHERE target_lore_entry_id = $1 OR target_actor_id = $2 OR target_item_id = $3
            OR target_ability_id = $4 OR target_scene_id = $5 OR target_objective_id = $6",
        pick(|t| match t {
            LinkTarget::LoreEntry(id) => Some(*id),
            _ => None,
        }),
        pick(|t| match t {
            LinkTarget::Actor(id) => Some(*id),
            _ => None,
        }),
        pick(|t| match t {
            LinkTarget::Item(id) => Some(*id),
            _ => None,
        }),
        pick(|t| match t {
            LinkTarget::Ability(id) => Some(*id),
            _ => None,
        }),
        pick(|t| match t {
            LinkTarget::Scene(id) => Some(*id),
            _ => None,
        }),
        pick(|t| match t {
            LinkTarget::Objective(id) => Some(*id),
            _ => None,
        }),
    )
    .fetch_all(&mut *conn)
    .await?;
    // Spec 108 (R4): a link inside a secret the reader may not see is
    // not a link for them.
    let mut rows: Vec<SourceRow> = stored
        .into_iter()
        .filter(|row| reader.sees_link_in(row.source_lore_entry_id, row.secret_key.as_deref()))
        .map(|row| {
            (
                row.source_lore_entry_id,
                row.source_actor_id,
                row.source_item_id,
                row.source_scene_id,
                row.source_objective_id,
                row.source_objective_task_id,
            )
        })
        .collect();
    // Spec 106 US7: an objective's giver and place link there too.
    rows.extend(
        objectives_naming_pg(conn, target)
            .await?
            .into_iter()
            .map(|id| (None, None, None, None, Some(id), None)),
    );

    let mut out: Vec<GraphQLBacklink> = Vec::new();
    for (lore, actor, item, scene, objective, task) in rows {
        // A sub-task's link is its objective's, and a hidden sub-task's
        // only for whoever runs the world.
        let task_objective = match task {
            Some(task) => {
                let row = sqlx::query!(
                    "SELECT objective_id, hidden FROM world_objective_tasks WHERE id = $1",
                    task
                )
                .fetch_one(&mut *conn)
                .await?;
                if row.hidden && !reader.runs_world() {
                    continue;
                }
                Some(row.objective_id)
            }
            None => None,
        };
        let Some(source) = lore
            .map(LinkTarget::LoreEntry)
            .or(actor.map(LinkTarget::Actor))
            .or(item.map(LinkTarget::Item))
            .or(scene.map(LinkTarget::Scene))
            .or(objective.or(task_objective).map(LinkTarget::Objective))
        else {
            continue;
        };
        if source == target || out.iter().any(|b| b.href == source.href(world_id)) {
            continue;
        }
        if reader.sees_pg(conn, source).await? != Some(true) {
            continue;
        }
        let title = match source {
            LinkTarget::LoreEntry(id) => {
                sqlx::query_scalar!("SELECT title FROM world_lore_entries WHERE id = $1", id)
                    .fetch_one(&mut *conn)
                    .await?
            }
            LinkTarget::Actor(id) => {
                sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", id)
                    .fetch_one(&mut *conn)
                    .await?
            }
            LinkTarget::Item(id) => {
                sqlx::query_scalar!("SELECT name FROM world_items WHERE id = $1", id)
                    .fetch_one(&mut *conn)
                    .await?
            }
            LinkTarget::Scene(id) => {
                sqlx::query_scalar!("SELECT name FROM scenes WHERE scene_id = $1", id)
                    .fetch_one(&mut *conn)
                    .await?
            }
            LinkTarget::Objective(id) => {
                sqlx::query_scalar!("SELECT title FROM world_objectives WHERE id = $1", id)
                    .fetch_one(&mut *conn)
                    .await?
            }
            LinkTarget::Ability(_) => continue,
        };
        out.push(backlink(world_id, source, title));
    }
    let order = |kind: LinkKind| match kind {
        LinkKind::LoreEntry => 0,
        LinkKind::Actor => 1,
        LinkKind::Item => 2,
        LinkKind::Scene => 3,
        LinkKind::Objective => 4,
        LinkKind::Ability => 5,
    };
    out.sort_by(|a, b| {
        order(a.kind)
            .cmp(&order(b.kind))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    Ok(out)
}

/// Objectives whose giver or place is `target`.
async fn objectives_naming_pg(
    conn: &mut sqlx::PgConnection,
    target: LinkTarget,
) -> Result<Vec<Uuid>, sqlx::Error> {
    match target {
        LinkTarget::Actor(id) => {
            sqlx::query_scalar!(
                "SELECT id FROM world_objectives WHERE giver_actor_id = $1",
                id
            )
            .fetch_all(&mut *conn)
            .await
        }
        LinkTarget::LoreEntry(id) => {
            sqlx::query_scalar!(
                "SELECT id FROM world_objectives WHERE place_lore_entry_id = $1",
                id
            )
            .fetch_all(&mut *conn)
            .await
        }
        LinkTarget::Scene(id) => {
            sqlx::query_scalar!(
                "SELECT id FROM world_objectives WHERE place_scene_id = $1",
                id
            )
            .fetch_all(&mut *conn)
            .await
        }
        _ => Ok(Vec::new()),
    }
}

/// [`super::carried_by_sync`] through sqlx.
pub async fn carried_by_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    item_id: Uuid,
    reader: &LinkReader,
) -> Result<Vec<GraphQLBacklink>, sqlx::Error> {
    let actors = sqlx::query!(
        "SELECT DISTINCT a.id, a.label FROM world_actor_inventory i
         INNER JOIN world_actors a ON a.id = i.actor_id
         WHERE i.item_id = $1",
        item_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.label))
    .collect();
    visible_actors_pg(conn, world_id, actors, reader).await
}

/// [`super::appearing_sync`] through sqlx.
pub async fn appearing_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    scene_id: Uuid,
    reader: &LinkReader,
) -> Result<Vec<GraphQLBacklink>, sqlx::Error> {
    let actors = sqlx::query!(
        "SELECT DISTINCT a.id, a.label FROM tokens t
         INNER JOIN world_actors a ON t.actor_id = a.id
         WHERE t.scene_id = $1",
        scene_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.label))
    .collect();
    visible_actors_pg(conn, world_id, actors, reader).await
}

/// [`super::carries_sync`] through sqlx.
pub async fn carries_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<GraphQLBacklink>, sqlx::Error> {
    let mut items: Vec<(Uuid, String)> = sqlx::query!(
        "SELECT DISTINCT it.id, it.name FROM world_actor_inventory i
         INNER JOIN world_items it ON it.id = i.item_id
         WHERE i.actor_id = $1",
        actor_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.name))
    .collect();
    items.sort_by_key(|(_, name)| name.to_lowercase());
    Ok(items
        .into_iter()
        .map(|(id, name)| backlink(world_id, LinkTarget::Item(id), name))
        .collect())
}

async fn visible_actors_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    mut actors: Vec<(Uuid, String)>,
    reader: &LinkReader,
) -> Result<Vec<GraphQLBacklink>, sqlx::Error> {
    actors.sort_by_key(|(_, label)| label.to_lowercase());
    let mut out = Vec::new();
    for (id, label) in actors {
        if reader.sees_pg(conn, LinkTarget::Actor(id)).await? == Some(true) {
            out.push(backlink(world_id, LinkTarget::Actor(id), label));
        }
    }
    Ok(out)
}

/// Whether `target` belongs to `world_id`.
pub(super) async fn in_world_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    target: LinkTarget,
) -> Result<bool, sqlx::Error> {
    match target {
        LinkTarget::LoreEntry(id) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_lore_entries WHERE id = $1 AND world_id = $2) AS "found!""#,
            id,
            world_id
        )
        .fetch_one(&mut *conn)
        .await,
        LinkTarget::Actor(id) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_actors WHERE id = $1 AND world_id = $2) AS "found!""#,
            id,
            world_id
        )
        .fetch_one(&mut *conn)
        .await,
        LinkTarget::Item(id) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_items WHERE id = $1 AND world_id = $2) AS "found!""#,
            id,
            world_id
        )
        .fetch_one(&mut *conn)
        .await,
        LinkTarget::Ability(id) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_abilities WHERE id = $1 AND world_id = $2) AS "found!""#,
            id,
            world_id
        )
        .fetch_one(&mut *conn)
        .await,
        LinkTarget::Scene(id) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM scenes WHERE scene_id = $1 AND world_id = $2) AS "found!""#,
            id,
            world_id
        )
        .fetch_one(&mut *conn)
        .await,
        LinkTarget::Objective(id) => sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_objectives WHERE id = $1 AND world_id = $2) AS "found!""#,
            id,
            world_id
        )
        .fetch_one(&mut *conn)
        .await,
    }
}
