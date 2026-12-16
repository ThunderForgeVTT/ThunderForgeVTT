//! Spec 109: the link reads and writes objectives need, through sqlx.
//!
//! Private twins of `markdown::links` (`resolve_title`, `extract_and_resolve`,
//! `replace_links`, `render_links` with `Written::By`) and of
//! `LinkReader::sees`, which are area C's and still Diesel. The same
//! queries in the same order; the visibility decisions are `LinkReader`'s
//! own (`sees_lore`, `sees_actor`, ...), so who sees what is stated once.
//! TODO(109): switch to area C's twins when they land (T031).

use once_cell::sync::Lazy;
use regex::Regex;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::markdown::links::{LinkReader, LinkSource, LinkTarget};

/// `markdown::links::LINK_PATTERN`.
static LINK_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]").expect("valid regex"));

/// One `[[...]]` occurrence and what it resolved to.
pub(crate) struct Resolved {
    pub placeholder: String,
    pub raw_title: String,
    pub display: String,
    pub target: Option<LinkTarget>,
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `markdown::links::resolve_title` through sqlx.
pub(crate) async fn resolve_title_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    title: &str,
    reader: &LinkReader,
) -> Result<Option<LinkTarget>, sqlx::Error> {
    let lore = sqlx::query!(
        "SELECT id, hidden FROM world_lore_entries
         WHERE world_id = $1 AND title ILIKE $2 ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = lore.iter().find(|r| reader.sees_lore(r.id, r.hidden)) {
        return Ok(Some(LinkTarget::LoreEntry(row.id)));
    }
    let aliased = sqlx::query!(
        "SELECT e.id, e.hidden FROM world_lore_aliases AS a
         INNER JOIN world_lore_entries AS e ON e.id = a.lore_entry_id
         WHERE a.world_id = $1 AND a.alias ILIKE $2",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = aliased.iter().find(|r| reader.sees_lore(r.id, r.hidden)) {
        return Ok(Some(LinkTarget::LoreEntry(row.id)));
    }
    let actors = sqlx::query!(
        "SELECT id, is_npc, visible_to_players FROM world_actors
         WHERE world_id = $1 AND label ILIKE $2 ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = actors
        .iter()
        .find(|r| reader.sees_actor(r.id, r.is_npc, r.visible_to_players))
    {
        return Ok(Some(LinkTarget::Actor(row.id)));
    }
    if let Some(id) = sqlx::query_scalar!(
        "SELECT id FROM world_items
         WHERE world_id = $1 AND name ILIKE $2 ORDER BY created_at ASC LIMIT 1",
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
         WHERE world_id = $1 AND name ILIKE $2 ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = abilities.iter().find(|r| reader.sees_ability(r.gm_only)) {
        return Ok(Some(LinkTarget::Ability(row.id)));
    }
    let scenes = sqlx::query!(
        "SELECT scene_id, hidden FROM scenes
         WHERE world_id = $1 AND name ILIKE $2 ORDER BY created_at ASC",
        world_id,
        title,
    )
    .fetch_all(&mut *conn)
    .await?;
    if let Some(row) = scenes.iter().find(|r| reader.sees_scene(r.hidden)) {
        return Ok(Some(LinkTarget::Scene(row.scene_id)));
    }
    let objectives = sqlx::query_scalar!(
        "SELECT id FROM world_objectives
         WHERE world_id = $1 AND title ILIKE $2 ORDER BY created_at ASC",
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

/// `markdown::links::rewrite` + `extract_and_resolve` through sqlx: every
/// `[[...]]` in order, resolved in `reader`'s view, and the source with each
/// replaced by its placeholder.
pub(crate) async fn extract_and_resolve_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    markdown: &str,
    reader: &LinkReader,
) -> Result<(String, Vec<Resolved>), sqlx::Error> {
    let mut links = Vec::new();
    for caps in LINK_PATTERN.captures_iter(markdown) {
        let title = caps[1].trim().to_string();
        let display = caps
            .get(2)
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_else(|| title.clone());
        let target = resolve_title_pg(&mut *conn, world_id, &title, reader).await?;
        links.push(Resolved {
            placeholder: format!("\u{E001}LORELINK{}\u{E002}", links.len()),
            raw_title: title,
            display,
            target,
        });
    }
    let mut next = 0;
    let rewritten = LINK_PATTERN
        .replace_all(markdown, |_: &regex::Captures| {
            let placeholder = links[next].placeholder.clone();
            next += 1;
            placeholder
        })
        .into_owned();
    Ok((rewritten, links))
}

/// `markdown::links::replace_links` through sqlx, for an objective's or a
/// sub-task's text (the only sources objectives write).
pub(crate) async fn replace_links_pg(
    conn: &mut PgConnection,
    source: LinkSource,
    links: &[Resolved],
) -> Result<(), sqlx::Error> {
    let (objective, task) = match source {
        LinkSource::Objective(id) => (Some(id), None),
        LinkSource::ObjectiveTask(id) => (None, Some(id)),
        _ => return Ok(()),
    };
    sqlx::query!(
        "DELETE FROM world_lore_links
         WHERE ($1::uuid IS NOT NULL AND source_objective_id = $1)
            OR ($2::uuid IS NOT NULL AND source_objective_task_id = $2)",
        objective,
        task,
    )
    .execute(&mut *conn)
    .await?;
    for link in links {
        let id_if = |want: fn(&LinkTarget) -> Option<Uuid>| link.target.as_ref().and_then(want);
        sqlx::query!(
            "INSERT INTO world_lore_links (id, source_objective_id, source_objective_task_id,
                 raw_title, target_kind, target_lore_entry_id, target_actor_id, target_item_id,
                 target_ability_id, target_scene_id, target_objective_id, secret_key)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, NULL)",
            Uuid::now_v7(),
            objective,
            task,
            link.raw_title,
            link.target.map(|t| t.kind()).unwrap_or("unresolved"),
            id_if(|t| match t {
                LinkTarget::LoreEntry(id) => Some(*id),
                _ => None,
            }),
            id_if(|t| match t {
                LinkTarget::Actor(id) => Some(*id),
                _ => None,
            }),
            id_if(|t| match t {
                LinkTarget::Item(id) => Some(*id),
                _ => None,
            }),
            id_if(|t| match t {
                LinkTarget::Ability(id) => Some(*id),
                _ => None,
            }),
            id_if(|t| match t {
                LinkTarget::Scene(id) => Some(*id),
                _ => None,
            }),
            id_if(|t| match t {
                LinkTarget::Objective(id) => Some(*id),
                _ => None,
            }),
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// `LinkReader::sees` through sqlx: whether `reader` may see `target`;
/// `None` when it no longer exists.
pub(crate) async fn sees_pg(
    reader: &LinkReader,
    conn: &mut PgConnection,
    target: LinkTarget,
) -> Result<Option<bool>, sqlx::Error> {
    Ok(match target {
        LinkTarget::LoreEntry(id) => {
            sqlx::query_scalar!("SELECT hidden FROM world_lore_entries WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
                .map(|hidden| reader.sees_lore(id, hidden))
        }
        LinkTarget::Actor(id) => sqlx::query!(
            "SELECT is_npc, visible_to_players FROM world_actors WHERE id = $1",
            id
        )
        .fetch_optional(&mut *conn)
        .await?
        .map(|r| reader.sees_actor(id, r.is_npc, r.visible_to_players)),
        LinkTarget::Item(id) => sqlx::query_scalar!(
            "SELECT EXISTS (SELECT 1 FROM world_items WHERE id = $1) AS \"exists!\"",
            id
        )
        .fetch_one(&mut *conn)
        .await?
        .then_some(true),
        LinkTarget::Ability(id) => {
            sqlx::query_scalar!("SELECT gm_only FROM world_abilities WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
                .map(|gm_only| reader.sees_ability(gm_only))
        }
        LinkTarget::Scene(id) => {
            sqlx::query_scalar!("SELECT hidden FROM scenes WHERE scene_id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
                .map(|hidden| reader.sees_scene(hidden))
        }
        LinkTarget::Objective(id) => sqlx::query_scalar!(
            "SELECT EXISTS (SELECT 1 FROM world_objectives WHERE id = $1) AS \"exists!\"",
            id
        )
        .fetch_one(&mut *conn)
        .await?
        .then(|| reader.sees_objective(id)),
    })
}

/// `markdown::links::render_links` with `Written::By(writer)` through sqlx:
/// `markdown` as safe HTML for `reader`, each link resolved in `writer`'s
/// view and shown only if `reader` may see where it leads.
pub(crate) async fn render_links_by_pg(
    conn: &mut PgConnection,
    world_id: Uuid,
    markdown: &str,
    writer: &LinkReader,
    reader: &LinkReader,
    show_broken: bool,
) -> Result<String, sqlx::Error> {
    let (rewritten, links) = extract_and_resolve_pg(&mut *conn, world_id, markdown, writer).await?;
    let mut out = crate::markdown::render_to_safe_html(&rewritten);
    for link in &links {
        let words = html_escape(&link.display);
        let seen = match link.target {
            Some(target) => sees_pg(reader, &mut *conn, target).await?,
            None => None,
        };
        let href = link.target.map(|t| t.href(world_id));
        let wanted = href.is_none()
            && reader.runs_world()
            && resolve_title_pg(
                &mut *conn,
                world_id,
                &link.raw_title,
                &LinkReader::game_master(),
            )
            .await?
            .is_none();
        let replacement = match (seen, href.as_ref()) {
            (Some(true), Some(href)) => {
                format!(
                    "<a class=\"lore-link\" href=\"{}\">{words}</a>",
                    html_escape(href)
                )
            }
            (Some(false), _) => words,
            (None, None) if wanted => format!(
                "<a class=\"lore-link-missing\" href=\"#\" data-title=\"{}\" title=\"Not yet written\">{words}</a>",
                html_escape(&link.raw_title)
            ),
            _ if show_broken => format!(
                "<span class=\"lore-link-broken\" title=\"This link leads nowhere\">{words}</span>"
            ),
            _ => words,
        };
        out = out.replace(&link.placeholder, &replacement);
    }
    Ok(out)
}
