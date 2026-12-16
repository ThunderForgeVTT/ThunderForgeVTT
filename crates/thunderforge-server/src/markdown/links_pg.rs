//! The database half of `links.rs`: resolving, storing and rendering links.
//!
//! A child of `links.rs`, so it shares that module's private pieces (the
//! link pattern, `PreparedLink::new`, `html_escape`).

use uuid::Uuid;

use super::{
    LINK_PATTERN, LinkReader, LinkSource, LinkTarget, PreparedLink, StoredLink, Written,
    html_escape,
};
use crate::auth::viewer::Viewer;

/// The first thing called `title` in `world_id` that `reader` may see, in
/// a fixed order of kinds: lore entry, actor, item, ability, scene. Within a
/// kind the oldest wins (FR-030a), so the same link resolves the same way.
pub async fn resolve_title_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    title: &str,
    reader: &LinkReader,
) -> Result<Option<LinkTarget>, sqlx::Error> {
    let lore = sqlx::query!(
        "SELECT id, hidden FROM world_lore_entries
         WHERE world_id = $1 AND title ILIKE $2
         ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = lore
        .into_iter()
        .find(|row| reader.sees_lore(row.id, row.hidden))
    {
        return Ok(Some(LinkTarget::LoreEntry(row.id)));
    }
    // Spec 108 (FR-015): another name for an entry, right after titles.
    let aliased = sqlx::query!(
        "SELECT e.id, e.hidden FROM world_lore_aliases a
         INNER JOIN world_lore_entries e ON e.id = a.lore_entry_id
         WHERE a.world_id = $1 AND a.alias ILIKE $2",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = aliased
        .into_iter()
        .find(|row| reader.sees_lore(row.id, row.hidden))
    {
        return Ok(Some(LinkTarget::LoreEntry(row.id)));
    }
    let actors = sqlx::query!(
        "SELECT id, is_npc, visible_to_players FROM world_actors
         WHERE world_id = $1 AND label ILIKE $2
         ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = actors
        .into_iter()
        .find(|row| reader.sees_actor(row.id, row.is_npc, row.visible_to_players))
    {
        return Ok(Some(LinkTarget::Actor(row.id)));
    }
    if let Some(id) = sqlx::query_scalar!(
        "SELECT id FROM world_items
         WHERE world_id = $1 AND name ILIKE $2
         ORDER BY created_at ASC
         LIMIT 1",
        world_id,
        title,
    )
    .fetch_optional(&mut *conn)
    .await?
    {
        return Ok(Some(LinkTarget::Item(id)));
    }
    let abilities = sqlx::query!(
        "SELECT id, gm_only FROM world_abilities
         WHERE world_id = $1 AND name ILIKE $2
         ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = abilities
        .into_iter()
        .find(|row| reader.sees_ability(row.gm_only))
    {
        return Ok(Some(LinkTarget::Ability(row.id)));
    }
    let scenes_named = sqlx::query!(
        "SELECT scene_id, hidden FROM scenes
         WHERE world_id = $1 AND name ILIKE $2
         ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = scenes_named
        .into_iter()
        .find(|row| reader.sees_scene(row.hidden))
    {
        return Ok(Some(LinkTarget::Scene(row.scene_id)));
    }
    // Spec 106 US7: objectives last, so a link that named something else
    // before objectives existed still leads there.
    let objectives = sqlx::query_scalar!(
        "SELECT id FROM world_objectives
         WHERE world_id = $1 AND title ILIKE $2
         ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(objectives
        .into_iter()
        .find(|id| reader.sees_objective(*id))
        .map(LinkTarget::Objective))
}

/// One `[[...]]` occurrence: its title and the words it shows.
struct Occurrence {
    title: String,
    display: String,
}

/// Every `[[...]]` in `markdown`, in order.
fn occurrences(markdown: &str) -> Vec<Occurrence> {
    LINK_PATTERN
        .captures_iter(markdown)
        .map(|caps| {
            let title = caps[1].trim().to_string();
            let display = caps
                .get(2)
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_else(|| title.clone());
            Occurrence { title, display }
        })
        .collect()
}

/// The targets already resolved, one per occurrence in order: the source with each occurrence replaced by its
/// placeholder, and the links.
fn rewrite_resolved(
    markdown: &str,
    world_id: Uuid,
    found: Vec<(Occurrence, Option<LinkTarget>)>,
) -> (String, Vec<PreparedLink>) {
    let mut links = Vec::with_capacity(found.len());
    let mut found = found.into_iter();
    let rewritten = LINK_PATTERN
        .replace_all(markdown, |_: &regex::Captures| {
            let placeholder = format!("\u{E001}LORELINK{}\u{E002}", links.len());
            let (occurrence, target) = found
                .next()
                .expect("one resolution per occurrence, in the same order");
            links.push(PreparedLink::new(
                placeholder.clone(),
                occurrence.title,
                occurrence.display,
                world_id,
                target,
            ));
            placeholder
        })
        .into_owned();
    (rewritten, links)
}

/// Extracts every `[[...]]` occurrence from `markdown` and resolves each in
/// `reader`'s view (see [`resolve_title_pg`]). At save time the reader is the
/// writer, and the result is what `world_lore_links` stores.
pub async fn extract_and_resolve_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    markdown: &str,
    reader: &LinkReader,
) -> Result<(String, Vec<PreparedLink>), sqlx::Error> {
    let mut found = Vec::new();
    for occurrence in occurrences(markdown) {
        let target = resolve_title_pg(conn, world_id, &occurrence.title, reader).await?;
        found.push((occurrence, target));
    }
    Ok(rewrite_resolved(markdown, world_id, found))
}

/// The `world_lore_links` source column `source` fills, one per kind, in
/// the order lore entry, actor, item, scene, objective, objective task,
/// session recap. Exactly one is `Some`.
type SourceColumns = [Option<Uuid>; 7];

fn source_columns(source: LinkSource) -> SourceColumns {
    let mut columns = [None; 7];
    let (slot, id) = match source {
        LinkSource::LoreEntry(id) => (0, id),
        LinkSource::Actor(id) => (1, id),
        LinkSource::Item(id) => (2, id),
        LinkSource::Scene(id) => (3, id),
        LinkSource::Objective(id) => (4, id),
        LinkSource::ObjectiveTask(id) => (5, id),
        LinkSource::SessionRecap(id) => (6, id),
    };
    columns[slot] = Some(id);
    columns
}

/// The links the last save of `source` stored.
pub async fn stored_links_pg(
    conn: &mut sqlx::PgConnection,
    source: LinkSource,
) -> Result<Vec<StoredLink>, sqlx::Error> {
    let [lore, actor, item, scene, objective, task, recap] = source_columns(source);
    // Every column but the source's is bound NULL, and `= NULL` is never
    // true, so this is the source's column alone.
    sqlx::query_as!(
        StoredLink,
        "SELECT raw_title, target_lore_entry_id, target_actor_id, target_item_id,
                target_ability_id, target_scene_id, target_objective_id
         FROM world_lore_links
         WHERE source_lore_entry_id = $1 OR source_actor_id = $2 OR source_item_id = $3
            OR source_scene_id = $4 OR source_objective_id = $5
            OR source_objective_task_id = $6 OR source_session_recap_id = $7",
        lore,
        actor,
        item,
        scene,
        objective,
        task,
        recap,
    )
    .fetch_all(&mut *conn)
    .await
}

/// Replaces the links stored for `source` with `links`, its text's links as
/// its writer's save resolved them (spec 105 T062): the old rows go, then the
/// new ones go in, in one statement each.
pub async fn replace_links_pg(
    conn: &mut sqlx::PgConnection,
    source: LinkSource,
    links: &[PreparedLink],
) -> Result<(), sqlx::Error> {
    let [lore, actor, item, scene, objective, task, recap] = source_columns(source);
    sqlx::query!(
        "DELETE FROM world_lore_links
         WHERE source_lore_entry_id = $1 OR source_actor_id = $2 OR source_item_id = $3
            OR source_scene_id = $4 OR source_objective_id = $5
            OR source_objective_task_id = $6 OR source_session_recap_id = $7",
        lore,
        actor,
        item,
        scene,
        objective,
        task,
        recap,
    )
    .execute(&mut *conn)
    .await?;
    if links.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = links.iter().map(|_| Uuid::now_v7()).collect();
    let raw_titles: Vec<String> = links.iter().map(|l| l.raw_title.clone()).collect();
    let kinds: Vec<String> = links.iter().map(|l| l.target_kind.to_string()).collect();
    let column = |pick: fn(&PreparedLink) -> Option<Uuid>| -> Vec<Option<Uuid>> {
        links.iter().map(pick).collect()
    };
    let target_lore = column(|l| l.target_lore_entry_id);
    let target_actor = column(|l| l.target_actor_id);
    let target_item = column(|l| l.target_item_id);
    let target_ability = column(|l| l.target_ability_id);
    let target_scene = column(|l| l.target_scene_id);
    let target_objective = column(|l| l.target_objective_id);
    let secret_keys: Vec<Option<String>> = links.iter().map(|l| l.secret_key.clone()).collect();
    sqlx::query!(
        "INSERT INTO world_lore_links (
             id, source_lore_entry_id, source_actor_id, source_item_id, source_scene_id,
             source_objective_id, source_objective_task_id, source_session_recap_id,
             raw_title, target_kind, target_lore_entry_id, target_actor_id, target_item_id,
             target_ability_id, target_scene_id, target_objective_id, secret_key)
         SELECT link.id, $2, $3, $4, $5, $6, $7, $8,
                link.raw_title, link.target_kind, link.target_lore_entry_id,
                link.target_actor_id, link.target_item_id, link.target_ability_id,
                link.target_scene_id, link.target_objective_id, link.secret_key
         FROM UNNEST($1::uuid[], $9::text[], $10::text[], $11::uuid[], $12::uuid[],
                     $13::uuid[], $14::uuid[], $15::uuid[], $16::uuid[], $17::text[])
              AS link(id, raw_title, target_kind, target_lore_entry_id, target_actor_id,
                      target_item_id, target_ability_id, target_scene_id,
                      target_objective_id, secret_key)",
        &ids,
        lore,
        actor,
        item,
        scene,
        objective,
        task,
        recap,
        &raw_titles,
        &kinds,
        &target_lore as &[Option<Uuid>],
        &target_actor as &[Option<Uuid>],
        &target_item as &[Option<Uuid>],
        &target_ability as &[Option<Uuid>],
        &target_scene as &[Option<Uuid>],
        &target_objective as &[Option<Uuid>],
        &secret_keys as &[Option<String>],
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Resolves `markdown` in the writer's view and stores its links for
/// `source`: what every save of a text with links does.
pub async fn save_links_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    source: LinkSource,
    markdown: &str,
    writer: Viewer,
) -> Result<(), sqlx::Error> {
    let reader = LinkReader::for_viewer_pg(conn, writer, world_id).await?;
    let (_, links) = extract_and_resolve_pg(conn, world_id, markdown, &reader).await?;
    replace_links_pg(conn, source, &links).await
}

/// Renders `markdown` to safe HTML for `reader`, with each link resolved as
/// its writer saw it and shown only if `reader` may see the target. With
/// `show_broken`, a link that leads nowhere is marked; otherwise it reads
/// as the words the author wrote.
pub async fn render_links_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    markdown: &str,
    written: Written<'_>,
    reader: &LinkReader,
    show_broken: bool,
) -> Result<String, sqlx::Error> {
    let public = LinkReader::public();
    let mut found = Vec::new();
    for occurrence in occurrences(markdown) {
        let target = match &written {
            Written::Stored(stored) => {
                let saved = stored
                    .iter()
                    .find(|row| row.raw_title.eq_ignore_ascii_case(&occurrence.title))
                    .and_then(LinkTarget::from_row);
                match saved {
                    Some(target) => Some(target),
                    // Unresolved when saved: what everyone may see may exist now.
                    None => resolve_title_pg(conn, world_id, &occurrence.title, &public).await?,
                }
            }
            Written::By(writer) => {
                resolve_title_pg(conn, world_id, &occurrence.title, writer).await?
            }
        };
        found.push((occurrence, target));
    }
    let (rewritten, links) = rewrite_resolved(markdown, world_id, found);
    let html = crate::markdown::render_to_safe_html(&rewritten);
    let mut out = html;
    for link in &links {
        let words = html_escape(&link.display);
        let seen = match link.target() {
            Some(target) => reader.sees_pg(conn, target).await?,
            None => None,
        };
        // Spec 108 (FR-013): a red link only where nothing by that name
        // exists at all; a link whose writer could not see its target is
        // not an invitation to write it twice.
        let wanted = link.href.is_none()
            && reader.runs_world()
            && resolve_title_pg(conn, world_id, &link.raw_title, &LinkReader::game_master())
                .await?
                .is_none();
        let replacement = match (seen, link.href.as_ref()) {
            (Some(true), Some(href)) => {
                format!(
                    "<a class=\"lore-link\" href=\"{}\">{words}</a>",
                    html_escape(href)
                )
            }
            // Hidden from this reader: the author's words, no target.
            (Some(false), _) => words,
            // Spec 108 (FR-013): leads nowhere yet, for whoever may write
            // the entry it asks for: one click creates it.
            (None, None) if wanted => format!(
                "<a class=\"lore-link-missing\" href=\"#\" data-title=\"{}\" title=\"Not yet written\">{words}</a>",
                html_escape(&link.raw_title)
            ),
            // Leads nowhere.
            _ if show_broken => format!(
                "<span class=\"lore-link-broken\" title=\"This link leads nowhere\">{words}</span>"
            ),
            _ => words,
        };
        out = out.replace(&link.placeholder, &replacement);
    }
    Ok(out)
}
