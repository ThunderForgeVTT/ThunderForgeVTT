//! Spec 012 (research.md §2): `[[Title]]` / `[[Title|Display]]` in-text
//! wiki-link extraction and resolution against lore entries and actors,
//! scoped to a world (FR-005, FR-006, FR-007, FR-007a).
//!
//! Because comrak's `unsafe_` render flag must stay `false` (see
//! `markdown::mod`'s doc comment), a `[[...]]` occurrence cannot become a
//! styled `<a class="...">`/broken-link `<span>` by injecting raw HTML into
//! the Markdown source — comrak would escape it. Instead, each occurrence is
//! replaced with an opaque placeholder token before rendering, and the token
//! is substituted for real (already-escaped) anchor/span HTML *after*
//! comrak+ammonia have produced the sanitized page.
//!
//! # Whose view a link resolves in (spec 105, FR-023a, FR-024, FR-025)
//!
//! A link resolves in its **writer's** view, once, when the text is saved:
//! [`extract_and_resolve`] with the writer's [`LinkReader`], stored as
//! `world_lore_links` rows. A name the writer may not see resolves to
//! nothing, exactly as a name nobody has used does, so typing a hidden name
//! tells the writer nothing.
//!
//! It is **read** in the reader's view: [`render_links`] takes what the
//! writer's save resolved, and shows it as a link only if this reader may
//! see the target. Otherwise the reader gets the words the author wrote.
//! A link the save left unresolved is tried again at read time, but only
//! against what everyone may see, so a link to an entry written later still
//! works while a player's link to a hidden one stays words for the Game
//! Master too. A link that leads nowhere is marked as such only for readers
//! who may edit the text.

use diesel::prelude::*;
use once_cell::sync::Lazy;
use regex::Regex;
use uuid::Uuid;

use crate::auth::viewer::Viewer;
use crate::schema::{
    scenes, world_abilities, world_actors, world_items, world_lore_entries, world_lore_links,
    world_objectives,
};

/// Matches `[[Title]]` or `[[Title|Display Text]]`. Title/Display may not
/// contain `]` or `|`.
static LINK_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]").expect("valid regex"));

/// What a link leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkTarget {
    LoreEntry(Uuid),
    Actor(Uuid),
    Item(Uuid),
    Ability(Uuid),
    Scene(Uuid),
    /// Spec 106 US7: an objective, seen only once shown.
    Objective(Uuid),
}

impl LinkTarget {
    pub fn kind(&self) -> &'static str {
        match self {
            LinkTarget::LoreEntry(_) => "lore_entry",
            LinkTarget::Actor(_) => "actor",
            LinkTarget::Item(_) => "item",
            LinkTarget::Ability(_) => "ability",
            LinkTarget::Scene(_) => "scene",
            LinkTarget::Objective(_) => "objective",
        }
    }

    pub fn href(&self, world_id: Uuid) -> String {
        match self {
            // Spec 105 (R9, FR-011): addressed by id, never by title.
            LinkTarget::LoreEntry(id) => format!("/world/{world_id}/lore/{id}/view"),
            LinkTarget::Actor(id) => format!("/world/{world_id}/actor/{id}/view"),
            LinkTarget::Item(id) => format!("/world/{world_id}/item/{id}/view"),
            LinkTarget::Ability(id) => format!("/world/{world_id}/ability/{id}/view"),
            LinkTarget::Scene(id) => format!("/world/{world_id}/scenes/{id}"),
            LinkTarget::Objective(id) => format!("/world/{world_id}/objectives/{id}"),
        }
    }

    fn from_row(row: &StoredLink) -> Option<Self> {
        row.target_lore_entry_id
            .map(LinkTarget::LoreEntry)
            .or(row.target_actor_id.map(LinkTarget::Actor))
            .or(row.target_item_id.map(LinkTarget::Item))
            .or(row.target_ability_id.map(LinkTarget::Ability))
            .or(row.target_scene_id.map(LinkTarget::Scene))
            .or(row.target_objective_id.map(LinkTarget::Objective))
    }
}

/// Whose eyes a link is resolved or read with; see `link_reader.rs`.
pub use crate::markdown::link_reader::LinkReader;

/// The first thing called `title` in `world_id` that `reader` may see, in
/// a fixed order of kinds: lore entry, actor, item, ability, scene. Within a
/// kind the oldest wins (FR-030a), so the same link resolves the same way.
pub fn resolve_title(
    conn: &mut PgConnection,
    world_id: Uuid,
    title: &str,
    reader: &LinkReader,
) -> QueryResult<Option<LinkTarget>> {
    let lore = world_lore_entries::table
        .filter(world_lore_entries::world_id.eq(world_id))
        .filter(world_lore_entries::title.ilike(title))
        .order(world_lore_entries::created_at.asc())
        .select((world_lore_entries::id, world_lore_entries::hidden))
        .load::<(Uuid, bool)>(conn)?;
    if let Some((id, _)) = lore
        .into_iter()
        .find(|(id, hidden)| reader.sees_lore(*id, *hidden))
    {
        return Ok(Some(LinkTarget::LoreEntry(id)));
    }
    // Spec 108 (FR-015): another name for an entry, right after titles.
    let aliased = crate::schema::world_lore_aliases::table
        .inner_join(world_lore_entries::table)
        .filter(crate::schema::world_lore_aliases::world_id.eq(world_id))
        .filter(crate::schema::world_lore_aliases::alias.ilike(title))
        .select((world_lore_entries::id, world_lore_entries::hidden))
        .load::<(Uuid, bool)>(conn)?;
    if let Some((id, _)) = aliased
        .into_iter()
        .find(|(id, hidden)| reader.sees_lore(*id, *hidden))
    {
        return Ok(Some(LinkTarget::LoreEntry(id)));
    }
    let actors = world_actors::table
        .filter(world_actors::world_id.eq(world_id))
        .filter(world_actors::label.ilike(title))
        .order(world_actors::created_at.asc())
        .select((
            world_actors::id,
            world_actors::is_npc,
            world_actors::visible_to_players,
        ))
        .load::<(Uuid, bool, bool)>(conn)?;
    if let Some((id, _, _)) = actors
        .into_iter()
        .find(|(id, npc, visible)| reader.sees_actor(*id, *npc, *visible))
    {
        return Ok(Some(LinkTarget::Actor(id)));
    }
    if let Some(id) = world_items::table
        .filter(world_items::world_id.eq(world_id))
        .filter(world_items::name.ilike(title))
        .order(world_items::created_at.asc())
        .select(world_items::id)
        .first::<Uuid>(conn)
        .optional()?
    {
        return Ok(Some(LinkTarget::Item(id)));
    }
    let abilities = world_abilities::table
        .filter(world_abilities::world_id.eq(world_id))
        .filter(world_abilities::name.ilike(title))
        .order(world_abilities::created_at.asc())
        .select((world_abilities::id, world_abilities::gm_only))
        .load::<(Uuid, bool)>(conn)?;
    if let Some((id, _)) = abilities
        .into_iter()
        .find(|(_, gm_only)| reader.sees_ability(*gm_only))
    {
        return Ok(Some(LinkTarget::Ability(id)));
    }
    let scenes_named = scenes::table
        .filter(scenes::world_id.eq(world_id))
        .filter(scenes::name.ilike(title))
        .order(scenes::created_at.asc())
        .select((scenes::scene_id, scenes::hidden))
        .load::<(Uuid, bool)>(conn)?;
    if let Some((id, _)) = scenes_named
        .into_iter()
        .find(|(_, hidden)| reader.sees_scene(*hidden))
    {
        return Ok(Some(LinkTarget::Scene(id)));
    }
    // Spec 106 US7: objectives last, so a link that named something else
    // before objectives existed still leads there.
    let objectives = world_objectives::table
        .filter(world_objectives::world_id.eq(world_id))
        .filter(world_objectives::title.ilike(title))
        .order(world_objectives::created_at.asc())
        .select(world_objectives::id)
        .load::<Uuid>(conn)?;
    Ok(objectives
        .into_iter()
        .find(|id| reader.sees_objective(*id))
        .map(LinkTarget::Objective))
}

/// One resolved (or unresolved) `[[...]]` occurrence, ready both for
/// persisting a `world_lore_links` row and for substituting real HTML in
/// place of its placeholder token.
#[derive(Debug, Clone)]
pub struct PreparedLink {
    /// Opaque token substituted into the Markdown source in place of the
    /// original `[[...]]` text; never seen by comrak as anything but
    /// plain text, so it survives rendering untouched.
    pub placeholder: String,
    pub raw_title: String,
    pub display: String,
    pub target_kind: &'static str,
    pub target_lore_entry_id: Option<Uuid>,
    pub target_actor_id: Option<Uuid>,
    pub target_item_id: Option<Uuid>,
    pub target_ability_id: Option<Uuid>,
    pub target_scene_id: Option<Uuid>,
    pub target_objective_id: Option<Uuid>,
    /// `None` for an unresolved link.
    pub href: Option<String>,
    /// Spec 108 (R4): the secret the link sits in ([`GM_ONLY`] for a
    /// field only the Game Master sees); `None` for a link anyone who
    /// sees the entry sees.
    pub secret_key: Option<String>,
}

impl PreparedLink {
    fn new(
        placeholder: String,
        raw_title: String,
        display: String,
        world_id: Uuid,
        target: Option<LinkTarget>,
    ) -> Self {
        let id_if = |want: fn(&LinkTarget) -> Option<Uuid>| target.as_ref().and_then(want);
        PreparedLink {
            placeholder,
            raw_title,
            display,
            target_kind: target.map(|t| t.kind()).unwrap_or("unresolved"),
            target_lore_entry_id: id_if(|t| match t {
                LinkTarget::LoreEntry(id) => Some(*id),
                _ => None,
            }),
            target_actor_id: id_if(|t| match t {
                LinkTarget::Actor(id) => Some(*id),
                _ => None,
            }),
            target_item_id: id_if(|t| match t {
                LinkTarget::Item(id) => Some(*id),
                _ => None,
            }),
            target_ability_id: id_if(|t| match t {
                LinkTarget::Ability(id) => Some(*id),
                _ => None,
            }),
            target_scene_id: id_if(|t| match t {
                LinkTarget::Scene(id) => Some(*id),
                _ => None,
            }),
            target_objective_id: id_if(|t| match t {
                LinkTarget::Objective(id) => Some(*id),
                _ => None,
            }),
            href: target.map(|t| t.href(world_id)),
            secret_key: None,
        }
    }

    pub fn target(&self) -> Option<LinkTarget> {
        self.target_lore_entry_id
            .map(LinkTarget::LoreEntry)
            .or(self.target_actor_id.map(LinkTarget::Actor))
            .or(self.target_item_id.map(LinkTarget::Item))
            .or(self.target_ability_id.map(LinkTarget::Ability))
            .or(self.target_scene_id.map(LinkTarget::Scene))
            .or(self.target_objective_id.map(LinkTarget::Objective))
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Calls `resolve` for every `[[...]]` in `markdown`, in order, and returns
/// the source with each occurrence replaced by its placeholder.
fn rewrite(
    markdown: &str,
    world_id: Uuid,
    mut resolve: impl FnMut(&str) -> QueryResult<Option<LinkTarget>>,
) -> QueryResult<(String, Vec<PreparedLink>)> {
    let mut links = Vec::new();
    let mut failure = None;
    let rewritten = LINK_PATTERN
        .replace_all(markdown, |caps: &regex::Captures| {
            let title = caps[1].trim().to_string();
            let display = caps
                .get(2)
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_else(|| title.clone());
            let placeholder = format!("\u{E001}LORELINK{}\u{E002}", links.len());
            let target = match resolve(&title) {
                Ok(target) => target,
                Err(e) => {
                    failure.get_or_insert(e);
                    None
                }
            };
            links.push(PreparedLink::new(
                placeholder.clone(),
                title,
                display,
                world_id,
                target,
            ));
            placeholder
        })
        .into_owned();
    match failure {
        Some(e) => Err(e),
        None => Ok((rewritten, links)),
    }
}

/// Extracts every `[[...]]` occurrence from `markdown` and resolves each in
/// `reader`'s view (see [`resolve_title`]). At save time the reader is the
/// writer, and the result is what `world_lore_links` stores.
///
/// Blocking — callers run this inside `tokio::task::spawn_blocking`.
pub fn extract_and_resolve(
    conn: &mut PgConnection,
    world_id: Uuid,
    markdown: &str,
    reader: &LinkReader,
) -> Result<(String, Vec<PreparedLink>), diesel::result::Error> {
    rewrite(markdown, world_id, |title| {
        resolve_title(conn, world_id, title, reader)
    })
}

/// What the writer's save resolved, one row per `[[...]]` occurrence.
#[derive(Debug, Clone, Queryable)]
pub struct StoredLink {
    pub raw_title: String,
    pub target_lore_entry_id: Option<Uuid>,
    pub target_actor_id: Option<Uuid>,
    pub target_item_id: Option<Uuid>,
    pub target_ability_id: Option<Uuid>,
    pub target_scene_id: Option<Uuid>,
    pub target_objective_id: Option<Uuid>,
}

/// The text a link was written in.
#[derive(Debug, Clone, Copy)]
pub enum LinkSource {
    LoreEntry(Uuid),
    Actor(Uuid),
    Item(Uuid),
    Scene(Uuid),
    /// Spec 106 US7: an objective's text, and a sub-task's.
    Objective(Uuid),
    ObjectiveTask(Uuid),
    /// Spec 108 (US5): a session recap's text.
    SessionRecap(Uuid),
}

/// The links the last save of `source` stored.
pub fn stored_links(conn: &mut PgConnection, source: LinkSource) -> QueryResult<Vec<StoredLink>> {
    let query = world_lore_links::table
        .select((
            world_lore_links::raw_title,
            world_lore_links::target_lore_entry_id,
            world_lore_links::target_actor_id,
            world_lore_links::target_item_id,
            world_lore_links::target_ability_id,
            world_lore_links::target_scene_id,
            world_lore_links::target_objective_id,
        ))
        .into_boxed();
    let query = match source {
        LinkSource::LoreEntry(id) => query.filter(world_lore_links::source_lore_entry_id.eq(id)),
        LinkSource::Actor(id) => query.filter(world_lore_links::source_actor_id.eq(id)),
        LinkSource::Item(id) => query.filter(world_lore_links::source_item_id.eq(id)),
        LinkSource::Scene(id) => query.filter(world_lore_links::source_scene_id.eq(id)),
        LinkSource::Objective(id) => query.filter(world_lore_links::source_objective_id.eq(id)),
        LinkSource::ObjectiveTask(id) => {
            query.filter(world_lore_links::source_objective_task_id.eq(id))
        }
        LinkSource::SessionRecap(id) => {
            query.filter(world_lore_links::source_session_recap_id.eq(id))
        }
    };
    query.load(conn)
}

/// Replaces the links stored for `source` with `links`, its text's links as
/// its writer's save resolved them (spec 105 T062).
pub fn replace_links(
    conn: &mut PgConnection,
    source: LinkSource,
    links: &[PreparedLink],
) -> QueryResult<()> {
    let existing = world_lore_links::table.into_boxed();
    let existing = match source {
        LinkSource::LoreEntry(id) => existing.filter(world_lore_links::source_lore_entry_id.eq(id)),
        LinkSource::Actor(id) => existing.filter(world_lore_links::source_actor_id.eq(id)),
        LinkSource::Item(id) => existing.filter(world_lore_links::source_item_id.eq(id)),
        LinkSource::Scene(id) => existing.filter(world_lore_links::source_scene_id.eq(id)),
        LinkSource::Objective(id) => existing.filter(world_lore_links::source_objective_id.eq(id)),
        LinkSource::ObjectiveTask(id) => {
            existing.filter(world_lore_links::source_objective_task_id.eq(id))
        }
        LinkSource::SessionRecap(id) => {
            existing.filter(world_lore_links::source_session_recap_id.eq(id))
        }
    };
    let ids: Vec<Uuid> = existing.select(world_lore_links::id).load(conn)?;
    diesel::delete(world_lore_links::table.filter(world_lore_links::id.eq_any(ids)))
        .execute(conn)?;
    let rows: Vec<crate::models::NewLoreLink> = links
        .iter()
        .map(|link| crate::models::NewLoreLink {
            id: Uuid::now_v7(),
            source_lore_entry_id: match source {
                LinkSource::LoreEntry(id) => Some(id),
                _ => None,
            },
            source_actor_id: match source {
                LinkSource::Actor(id) => Some(id),
                _ => None,
            },
            source_item_id: match source {
                LinkSource::Item(id) => Some(id),
                _ => None,
            },
            source_scene_id: match source {
                LinkSource::Scene(id) => Some(id),
                _ => None,
            },
            source_objective_id: match source {
                LinkSource::Objective(id) => Some(id),
                _ => None,
            },
            source_objective_task_id: match source {
                LinkSource::ObjectiveTask(id) => Some(id),
                _ => None,
            },
            source_session_recap_id: match source {
                LinkSource::SessionRecap(id) => Some(id),
                _ => None,
            },
            raw_title: link.raw_title.clone(),
            target_kind: link.target_kind.to_string(),
            target_lore_entry_id: link.target_lore_entry_id,
            target_actor_id: link.target_actor_id,
            target_item_id: link.target_item_id,
            target_ability_id: link.target_ability_id,
            target_scene_id: link.target_scene_id,
            target_objective_id: link.target_objective_id,
            secret_key: link.secret_key.clone(),
        })
        .collect();
    diesel::insert_into(world_lore_links::table)
        .values(rows)
        .execute(conn)?;
    Ok(())
}

/// Resolves `markdown` in the writer's view and stores its links for
/// `source`: what every save of a text with links does.
pub fn save_links(
    conn: &mut PgConnection,
    world_id: Uuid,
    source: LinkSource,
    markdown: &str,
    writer: Viewer,
) -> QueryResult<()> {
    let reader = LinkReader::for_viewer(conn, writer, world_id)?;
    let (_, links) = extract_and_resolve(conn, world_id, markdown, &reader)?;
    replace_links(conn, source, &links)
}

pub use super::lore_entry_links::{GM_ONLY, lore_entry_links_pg, reindex_lore_entry_pg};

#[path = "links_pg.rs"]
mod pg;
pub use pg::{
    extract_and_resolve_pg, render_links_pg, replace_links_pg, resolve_title_pg, save_links_pg,
    stored_links_pg,
};

/// How the writer's links are known when the text is read.
pub enum Written<'a> {
    /// As its last save stored them (lore, descriptions, summaries).
    Stored(&'a [StoredLink]),
    /// Resolved now in this view: text with no stored links, written by
    /// someone whose view is known (the Game Master's recap).
    By(&'a LinkReader),
}

/// Renders `markdown` to safe HTML for `reader`, with each link resolved as
/// its writer saw it and shown only if `reader` may see the target. With
/// `show_broken`, a link that leads nowhere is marked; otherwise it reads
/// as the words the author wrote.
pub fn render_links(
    conn: &mut PgConnection,
    world_id: Uuid,
    markdown: &str,
    written: Written<'_>,
    reader: &LinkReader,
    show_broken: bool,
) -> QueryResult<String> {
    let public = LinkReader::public();
    let (rewritten, links) = rewrite(markdown, world_id, |title| match &written {
        Written::Stored(stored) => {
            let saved = stored
                .iter()
                .find(|row| row.raw_title.eq_ignore_ascii_case(title))
                .and_then(LinkTarget::from_row);
            match saved {
                Some(target) => Ok(Some(target)),
                // Unresolved when saved: what everyone may see may exist now.
                None => resolve_title(conn, world_id, title, &public),
            }
        }
        Written::By(writer) => resolve_title(conn, world_id, title, writer),
    })?;
    let html = crate::markdown::render_to_safe_html(&rewritten);
    let mut out = html;
    for link in &links {
        let words = html_escape(&link.display);
        let seen = match link.target() {
            Some(target) => reader.sees(conn, target)?,
            None => None,
        };
        // Spec 108 (FR-013): a red link only where nothing by that name
        // exists at all; a link whose writer could not see its target is
        // not an invitation to write it twice.
        let wanted = link.href.is_none()
            && reader.runs_world()
            && resolve_title(conn, world_id, &link.raw_title, &LinkReader::game_master())?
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

/// Substitutes each `PreparedLink`'s placeholder token in `html` for a
/// styled anchor (resolved) or broken-link span (unresolved), with no
/// reader check. For tests and callers that resolved in the reader's view.
pub fn substitute_placeholders_into_html(html: &str, links: &[PreparedLink]) -> String {
    let mut out = html.to_string();
    for link in links {
        let replacement = match &link.href {
            Some(href) => format!(
                "<a class=\"lore-link\" href=\"{}\">{}</a>",
                html_escape(href),
                html_escape(&link.display)
            ),
            None => format!(
                "<span class=\"lore-link-broken\" title=\"Unresolved link\">{}</span>",
                html_escape(&link.display)
            ),
        };
        out = out.replace(&link.placeholder, &replacement);
    }
    out
}

#[cfg(test)]
#[path = "links_view_tests.rs"]
mod view_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{
        insert_test_scene, insert_test_user, insert_test_world, test_db,
    };
    use crate::test_support::test_app_state;
    use sqlx::PgConnection;

    async fn insert_lore_entry(
        conn: &mut PgConnection,
        world_id: Uuid,
        created_by: Uuid,
        title: &str,
        slug: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_lore_entries
                 (id, world_id, title, slug, content, created_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, '', $5, $6, $6)",
            id,
            world_id,
            title,
            slug,
            created_by,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("failed to insert test lore entry");
        id
    }

    async fn insert_actor(
        conn: &mut PgConnection,
        world_id: Uuid,
        scene_id: Uuid,
        created_by: Uuid,
        label: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_actors
                 (origin, id, world_id, scene_id, actor_type, game_system_id, label,
                  created_by, owned_by, is_public, is_npc, created_at, updated_at)
             VALUES ($1, $2, $3, $4, 'npc', 'generic', $5, $6, $6, false, true, $7, $7)",
            crate::compendium::origin::ContentOrigin::Authored
                as crate::compendium::origin::ContentOrigin,
            id,
            world_id,
            scene_id,
            label,
            created_by,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("failed to insert test actor");
        id
    }

    /// FR-005/FR-006: a `[[Title]]` occurrence resolves to an existing
    /// lore entry, and the placeholder round-trips into a real link.
    #[tokio::test]
    async fn resolves_link_to_existing_lore_entry() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);
        let entry_id = insert_lore_entry(&mut conn, world_id, owner_id, "Entry B", "entry-b").await;

        let (rewritten, links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "See [[Entry B]] for details.",
            &LinkReader::game_master(),
        )
        .await
        .expect("resolution should succeed");

        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target_kind, "lore_entry");
        assert_eq!(links[0].target_lore_entry_id, Some(entry_id));
        assert!(rewritten.contains(&links[0].placeholder));
        assert!(!rewritten.contains("[[Entry B]]"));

        let html = substitute_placeholders_into_html("<p>See PLACEHOLDER for details.</p>", &links);
        // (placeholder token itself is opaque; just confirm substitution produces a real anchor)
        let html2 = substitute_placeholders_into_html(&rewritten, &links);
        assert!(html2.contains("<a class=\"lore-link\""), "{html2}");
        let _ = html;
    }

    /// FR-005: a `[[Title]]` occurrence resolves to an existing actor
    /// when no lore entry matches.
    #[tokio::test]
    async fn resolves_link_to_existing_actor() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);
        let actor_id = insert_actor(&mut conn, world_id, scene_id, owner_id, "Bo Jangles").await;

        let (_rewritten, links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "Meet [[Bo Jangles]].",
            &LinkReader::game_master(),
        )
        .await
        .expect("resolution should succeed");

        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target_kind, "actor");
        assert_eq!(links[0].target_actor_id, Some(actor_id));
    }

    /// FR-007: a title matching neither a lore entry nor an actor is
    /// unresolved, and renders as a broken-link span, not a crash.
    #[tokio::test]
    async fn unresolved_link_renders_as_broken_span() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);

        let (rewritten, links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "[[Nonexistent Title]]",
            &LinkReader::game_master(),
        )
        .await
        .expect("resolution should succeed even with no match");

        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target_kind, "unresolved");
        assert!(links[0].href.is_none());

        let html = substitute_placeholders_into_html(&rewritten, &links);
        assert!(html.contains("lore-link-broken"), "{html}");
    }

    /// FR-007a: when a title matches both a lore entry and an actor, the
    /// lore entry wins the deterministic tie-break.
    #[tokio::test]
    async fn lore_entry_wins_over_actor_on_title_collision() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);
        let entry_id =
            insert_lore_entry(&mut conn, world_id, owner_id, "Ambiguous", "ambiguous").await;
        insert_actor(&mut conn, world_id, scene_id, owner_id, "Ambiguous").await;

        let (_rewritten, links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "[[Ambiguous]]",
            &LinkReader::game_master(),
        )
        .await
        .expect("resolution should succeed");

        assert_eq!(links[0].target_kind, "lore_entry");
        assert_eq!(links[0].target_lore_entry_id, Some(entry_id));
    }

    /// `[[Title|Display]]` uses the display text as the link's visible
    /// text while resolving against the title.
    #[tokio::test]
    async fn supports_display_text_syntax() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);
        insert_lore_entry(&mut conn, world_id, owner_id, "Entry B", "entry-b").await;

        let (_rewritten, links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "[[Entry B|the ruins]]",
            &LinkReader::game_master(),
        )
        .await
        .expect("should resolve");

        assert_eq!(links[0].raw_title, "Entry B");
        assert_eq!(links[0].display, "the ruins");
    }

    async fn insert_ability(
        conn: &mut PgConnection,
        world_id: Uuid,
        owner_id: Uuid,
        name: &str,
        gm_only: bool,
    ) -> Uuid {
        sqlx::query_scalar!(
            "INSERT INTO world_abilities
                 (origin, world_id, name, classification, gm_only, created_by, updated_by)
             VALUES ($1, $2, $3, 'spell', $4, $5, $5)
             RETURNING id",
            crate::compendium::origin::ContentOrigin::Authored
                as crate::compendium::origin::ContentOrigin,
            world_id,
            name,
            gm_only,
            owner_id,
        )
        .fetch_one(&mut *conn)
        .await
        .expect("insert ability")
    }

    /// FR-028: a title matching only an ability resolves to it.
    #[tokio::test]
    async fn resolves_link_to_existing_ability() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);
        let ability_id = insert_ability(&mut conn, world_id, owner_id, "Fireball", false).await;

        let (_rewritten, links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "Cast [[Fireball]] now.",
            &LinkReader::game_master(),
        )
        .await
        .expect("should resolve");

        assert_eq!(links[0].target_kind, "ability");
        assert_eq!(links[0].target_ability_id, Some(ability_id));
        assert!(
            links[0]
                .href
                .as_deref()
                .unwrap()
                .contains(&format!("/ability/{ability_id}/view"))
        );
    }

    /// Abilities append LAST in the cascade, so an item of the same name still
    /// wins. Appending rather than inserting is what guarantees no
    /// already-saved link changes target when abilities were introduced.
    #[tokio::test]
    async fn item_wins_over_ability_on_title_collision() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);

        let item_id = sqlx::query_scalar!(
            "INSERT INTO world_items (origin, world_id, name, created_by)
             VALUES ($1, $2, 'Overlap', $3)
             RETURNING id",
            crate::compendium::origin::ContentOrigin::Authored
                as crate::compendium::origin::ContentOrigin,
            world_id,
            owner_id,
        )
        .fetch_one(&mut *conn)
        .await
        .expect("insert item");
        insert_ability(&mut conn, world_id, owner_id, "Overlap", false).await;

        let (_rewritten, links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "[[Overlap]]",
            &LinkReader::game_master(),
        )
        .await
        .expect("should resolve");

        assert_eq!(links[0].target_kind, "item");
        assert_eq!(links[0].target_item_id, Some(item_id));
    }

    /// FR-030a: duplicate ability names are permitted (FR-006), so resolution
    /// must be deterministic — the earliest-created wins, stably. Without the
    /// explicit ORDER BY, Postgres may return either row.
    #[tokio::test]
    async fn duplicate_ability_names_resolve_to_the_oldest() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);

        let first = insert_ability(&mut conn, world_id, owner_id, "Twin", false).await;
        // Ensure a distinct created_at ordering.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = insert_ability(&mut conn, world_id, owner_id, "Twin", false).await;
        assert_ne!(first, second);

        for _ in 0..5 {
            let (_r, links) =
                extract_and_resolve_pg(&mut conn, world_id, "[[Twin]]", &LinkReader::game_master())
                    .await
                    .expect("should resolve");
            assert_eq!(
                links[0].target_ability_id,
                Some(first),
                "the earliest-created ability must win, stably across reads"
            );
        }
    }

    /// FR-030b: resolution is viewer-dependent. The same Markdown yields a
    /// working link for a DM and an unresolved span for a player.
    #[tokio::test]
    async fn gm_only_ability_is_unresolved_for_a_non_dm_reader() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);
        let secret_id = insert_ability(&mut conn, world_id, owner_id, "Soul Harvest", true).await;

        let (_r, dm_links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "[[Soul Harvest]]",
            &LinkReader::game_master(),
        )
        .await
        .unwrap();
        assert_eq!(dm_links[0].target_kind, "ability");
        assert_eq!(dm_links[0].target_ability_id, Some(secret_id));

        let (_r, player_links) = extract_and_resolve_pg(
            &mut conn,
            world_id,
            "[[Soul Harvest]]",
            &LinkReader::public(),
        )
        .await
        .unwrap();
        assert_eq!(
            player_links[0].target_kind, "unresolved",
            "a player must not get a working link to a GM-only ability"
        );
        assert_eq!(player_links[0].target_ability_id, None);
        assert!(player_links[0].href.is_none());
    }

    /// A non-DM's link falls through to the earliest *visible* match, skipping
    /// a hidden one — so the same title can legitimately resolve differently
    /// for a DM and a player. That is the intended effect of hiding.
    #[tokio::test]
    async fn a_player_resolves_past_a_hidden_ability_to_the_visible_one() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let world_id = insert_test_world(&mut db, owner_id);

        let hidden = insert_ability(&mut conn, world_id, owner_id, "Echo", true).await;
        std::thread::sleep(std::time::Duration::from_millis(5));
        let visible = insert_ability(&mut conn, world_id, owner_id, "Echo", false).await;

        let (_r, dm_links) =
            extract_and_resolve_pg(&mut conn, world_id, "[[Echo]]", &LinkReader::game_master())
                .await
                .unwrap();
        assert_eq!(
            dm_links[0].target_ability_id,
            Some(hidden),
            "DM gets the oldest overall"
        );

        let (_r, player_links) =
            extract_and_resolve_pg(&mut conn, world_id, "[[Echo]]", &LinkReader::public())
                .await
                .unwrap();
        assert_eq!(
            player_links[0].target_ability_id,
            Some(visible),
            "a player resolves past the hidden one to the earliest visible match"
        );
    }
}
