//! Spec 105 US5 (FR-022): what links to a thing, from every kind of text,
//! and what touches it: the characters carrying an item, the characters
//! appearing in a scene, what a character carries.
//!
//! Every list is in the reader's view: a source or a character they may
//! not see is left out, title and all.

use async_graphql::{Context, Enum, Error, Result as GraphQLResult, SimpleObject};
use diesel::prelude::*;
use uuid::Uuid;

use crate::auth::viewer::viewer_for;
use crate::graphql::app_state;
use crate::markdown::links::{LinkReader, LinkTarget};
use crate::schema::{
    scenes, tokens, world_actor_inventory, world_actors, world_items, world_lore_entries,
    world_lore_links, world_objective_tasks, world_objectives,
};

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    LoreEntry,
    Actor,
    Item,
    Ability,
    Scene,
    /// Spec 106 US7.
    Objective,
}

/// One thing that links here, or touches it.
#[derive(SimpleObject, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "Backlink")]
pub struct GraphQLBacklink {
    pub kind: LinkKind,
    pub id: Uuid,
    pub title: String,
    pub href: String,
}

fn backlink(world_id: Uuid, target: LinkTarget, title: String) -> GraphQLBacklink {
    let (kind, id) = match target {
        LinkTarget::LoreEntry(id) => (LinkKind::LoreEntry, id),
        LinkTarget::Actor(id) => (LinkKind::Actor, id),
        LinkTarget::Item(id) => (LinkKind::Item, id),
        LinkTarget::Ability(id) => (LinkKind::Ability, id),
        LinkTarget::Scene(id) => (LinkKind::Scene, id),
        LinkTarget::Objective(id) => (LinkKind::Objective, id),
    };
    GraphQLBacklink {
        kind,
        id,
        title,
        href: target.href(world_id),
    }
}

/// The texts linking to `target` that `reader` may see, lore first, each
/// source once, by title within its kind.
pub fn backlinks_sync(
    conn: &mut PgConnection,
    world_id: Uuid,
    target: LinkTarget,
    reader: &LinkReader,
) -> QueryResult<Vec<GraphQLBacklink>> {
    let query = world_lore_links::table
        .select((
            world_lore_links::source_lore_entry_id,
            world_lore_links::source_actor_id,
            world_lore_links::source_item_id,
            world_lore_links::source_scene_id,
            world_lore_links::source_objective_id,
            world_lore_links::source_objective_task_id,
            world_lore_links::secret_key,
        ))
        .into_boxed();
    let query = match target {
        LinkTarget::LoreEntry(id) => query.filter(world_lore_links::target_lore_entry_id.eq(id)),
        LinkTarget::Actor(id) => query.filter(world_lore_links::target_actor_id.eq(id)),
        LinkTarget::Item(id) => query.filter(world_lore_links::target_item_id.eq(id)),
        LinkTarget::Ability(id) => query.filter(world_lore_links::target_ability_id.eq(id)),
        LinkTarget::Scene(id) => query.filter(world_lore_links::target_scene_id.eq(id)),
        LinkTarget::Objective(id) => query.filter(world_lore_links::target_objective_id.eq(id)),
    };
    type Row = (
        Option<Uuid>,
        Option<Uuid>,
        Option<Uuid>,
        Option<Uuid>,
        Option<Uuid>,
        Option<Uuid>,
        Option<String>,
    );
    // Spec 108 (R4): a link inside a secret the reader may not see is
    // not a link for them.
    let mut rows: Vec<_> = query
        .load::<Row>(conn)?
        .into_iter()
        .filter(|row| reader.sees_link_in(row.0, row.6.as_deref()))
        .map(|(lore, actor, item, scene, objective, task, _)| {
            (lore, actor, item, scene, objective, task)
        })
        .collect();
    // Spec 106 US7: an objective's giver and place link there too.
    rows.extend(
        objectives_naming(conn, target)?
            .into_iter()
            .map(|id| (None, None, None, None, Some(id), None)),
    );

    let mut out: Vec<GraphQLBacklink> = Vec::new();
    for (lore, actor, item, scene, objective, task) in rows {
        // A sub-task's link is its objective's, and a hidden sub-task's
        // only for whoever runs the world.
        let task_objective = match task {
            Some(task) => {
                let (objective, hidden) = world_objective_tasks::table
                    .find(task)
                    .select((
                        world_objective_tasks::objective_id,
                        world_objective_tasks::hidden,
                    ))
                    .first::<(Uuid, bool)>(conn)?;
                if hidden && !reader.runs_world() {
                    continue;
                }
                Some(objective)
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
        if reader.sees(conn, source)? != Some(true) {
            continue;
        }
        let title = match source {
            LinkTarget::LoreEntry(id) => world_lore_entries::table
                .find(id)
                .select(world_lore_entries::title)
                .first::<String>(conn)?,
            LinkTarget::Actor(id) => world_actors::table
                .find(id)
                .select(world_actors::label)
                .first::<String>(conn)?,
            LinkTarget::Item(id) => world_items::table
                .find(id)
                .select(world_items::name)
                .first::<String>(conn)?,
            LinkTarget::Scene(id) => scenes::table
                .find(id)
                .select(scenes::name)
                .first::<String>(conn)?,
            LinkTarget::Objective(id) => world_objectives::table
                .find(id)
                .select(world_objectives::title)
                .first::<String>(conn)?,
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
fn objectives_naming(conn: &mut PgConnection, target: LinkTarget) -> QueryResult<Vec<Uuid>> {
    let q = world_objectives::table.select(world_objectives::id);
    match target {
        LinkTarget::Actor(id) => q.filter(world_objectives::giver_actor_id.eq(id)).load(conn),
        LinkTarget::LoreEntry(id) => q
            .filter(world_objectives::place_lore_entry_id.eq(id))
            .load(conn),
        LinkTarget::Scene(id) => q.filter(world_objectives::place_scene_id.eq(id)).load(conn),
        _ => Ok(Vec::new()),
    }
}

/// Characters `reader` may see whose inventory holds `item_id`.
pub fn carried_by_sync(
    conn: &mut PgConnection,
    world_id: Uuid,
    item_id: Uuid,
    reader: &LinkReader,
) -> QueryResult<Vec<GraphQLBacklink>> {
    let actors = world_actor_inventory::table
        .inner_join(world_actors::table)
        .filter(world_actor_inventory::item_id.eq(item_id))
        .select((world_actors::id, world_actors::label))
        .distinct()
        .load::<(Uuid, String)>(conn)?;
    visible_actors(conn, world_id, actors, reader)
}

/// Characters `reader` may see with a token in `scene_id`.
pub fn appearing_sync(
    conn: &mut PgConnection,
    world_id: Uuid,
    scene_id: Uuid,
    reader: &LinkReader,
) -> QueryResult<Vec<GraphQLBacklink>> {
    let actors = tokens::table
        .inner_join(world_actors::table.on(tokens::actor_id.eq(world_actors::id.nullable())))
        .filter(tokens::scene_id.eq(scene_id))
        .select((world_actors::id, world_actors::label))
        .distinct()
        .load::<(Uuid, String)>(conn)?;
    visible_actors(conn, world_id, actors, reader)
}

/// What `actor_id` carries, each item once.
pub fn carries_sync(
    conn: &mut PgConnection,
    world_id: Uuid,
    actor_id: Uuid,
) -> QueryResult<Vec<GraphQLBacklink>> {
    let mut items = world_actor_inventory::table
        .inner_join(world_items::table)
        .filter(world_actor_inventory::actor_id.eq(actor_id))
        .select((world_items::id, world_items::name))
        .distinct()
        .load::<(Uuid, String)>(conn)?;
    items.sort_by_key(|(_, name)| name.to_lowercase());
    Ok(items
        .into_iter()
        .map(|(id, name)| backlink(world_id, LinkTarget::Item(id), name))
        .collect())
}

fn visible_actors(
    conn: &mut PgConnection,
    world_id: Uuid,
    mut actors: Vec<(Uuid, String)>,
    reader: &LinkReader,
) -> QueryResult<Vec<GraphQLBacklink>> {
    actors.sort_by_key(|(_, label)| label.to_lowercase());
    let mut out = Vec::new();
    for (id, label) in actors {
        if reader.sees(conn, LinkTarget::Actor(id))? == Some(true) {
            out.push(backlink(world_id, LinkTarget::Actor(id), label));
        }
    }
    Ok(out)
}

/// Runs `f` with the reader's view of `world_id`, off the async runtime.
pub async fn in_reader_view<T: Send + 'static>(
    ctx: &Context<'_>,
    world_id: Uuid,
    f: impl FnOnce(&mut PgConnection, &LinkReader) -> QueryResult<T> + Send + 'static,
) -> GraphQLResult<T> {
    let state = app_state(ctx)?;
    let viewer = viewer_for(ctx, world_id).await?;
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    tokio::task::spawn_blocking(move || {
        let reader = LinkReader::for_viewer(&mut conn, viewer, world_id)?;
        f(&mut conn, &reader)
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|e| Error::new(format!("Failed to load links: {e}")))
}

/// `backlinks` for any kind.
pub async fn backlinks(
    ctx: &Context<'_>,
    world_id: Uuid,
    target: LinkTarget,
) -> GraphQLResult<Vec<GraphQLBacklink>> {
    in_reader_view(ctx, world_id, move |conn, reader| {
        backlinks_sync(conn, world_id, target, reader)
    })
    .await
}

#[derive(Default)]
pub struct BacklinksQuery;

#[async_graphql::Object]
impl BacklinksQuery {
    /// Spec 105 (FR-022): what links to one thing, for a page's "Linked
    /// from" panel. Empty when the reader may not see the thing itself.
    async fn backlinks(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        kind: LinkKind,
        id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLBacklink>> {
        let target = match kind {
            LinkKind::LoreEntry => LinkTarget::LoreEntry(id),
            LinkKind::Actor => LinkTarget::Actor(id),
            LinkKind::Item => LinkTarget::Item(id),
            LinkKind::Ability => LinkTarget::Ability(id),
            LinkKind::Scene => LinkTarget::Scene(id),
            LinkKind::Objective => LinkTarget::Objective(id),
        };
        in_reader_view(ctx, world_id, move |conn, reader| {
            // `sees` also answers "not in this world" as not seen.
            if !in_world(conn, world_id, target)? || reader.sees(conn, target)? != Some(true) {
                return Ok(Vec::new());
            }
            backlinks_sync(conn, world_id, target, reader)
        })
        .await
    }
}

/// Whether `target` belongs to `world_id`.
fn in_world(conn: &mut PgConnection, world_id: Uuid, target: LinkTarget) -> QueryResult<bool> {
    use crate::schema::world_abilities;
    use diesel::dsl::{exists, select};
    match target {
        LinkTarget::LoreEntry(id) => select(exists(
            world_lore_entries::table
                .filter(world_lore_entries::id.eq(id))
                .filter(world_lore_entries::world_id.eq(world_id)),
        ))
        .get_result(conn),
        LinkTarget::Actor(id) => select(exists(
            world_actors::table
                .filter(world_actors::id.eq(id))
                .filter(world_actors::world_id.eq(world_id)),
        ))
        .get_result(conn),
        LinkTarget::Item(id) => select(exists(
            world_items::table
                .filter(world_items::id.eq(id))
                .filter(world_items::world_id.eq(world_id)),
        ))
        .get_result(conn),
        LinkTarget::Ability(id) => select(exists(
            world_abilities::table
                .filter(world_abilities::id.eq(id))
                .filter(world_abilities::world_id.eq(world_id)),
        ))
        .get_result(conn),
        LinkTarget::Scene(id) => select(exists(
            scenes::table
                .filter(scenes::scene_id.eq(id))
                .filter(scenes::world_id.eq(world_id)),
        ))
        .get_result(conn),
        LinkTarget::Objective(id) => select(exists(
            world_objectives::table
                .filter(world_objectives::id.eq(id))
                .filter(world_objectives::world_id.eq(world_id)),
        ))
        .get_result(conn),
    }
}

#[cfg(test)]
#[path = "backlinks_tests.rs"]
mod tests;
