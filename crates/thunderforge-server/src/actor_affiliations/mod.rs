//! Spec 132: where an actor belongs, its home town and its faction.
//!
//! Each is a lore entry of the actor's world or a plain text. A text is seen
//! by whoever sees the actor. An entry is seen by whoever may read that
//! entry, and to anybody else the actor has no home town at all: not its
//! name, and not that one is set.

use std::collections::{HashMap, HashSet};

use async_graphql::{Enum, SimpleObject};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::lore_visibility::{LoreVisibility, retain_visible_pg};
use crate::auth::viewer::Viewer;
use crate::auth::world_membership::require_world_member_pg;

/// The longest text a home town or faction can be, in characters.
pub const MAX_TEXT: usize = 120;

/// The two ways an actor belongs somewhere.
#[derive(Enum, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AffiliationKind {
    Home,
    Faction,
}

impl AffiliationKind {
    pub fn as_db_str(self) -> &'static str {
        match self {
            AffiliationKind::Home => "home",
            AffiliationKind::Faction => "faction",
        }
    }

    pub fn from_db_str(stored: &str) -> Option<Self> {
        match stored {
            "home" => Some(AffiliationKind::Home),
            "faction" => Some(AffiliationKind::Faction),
            _ => None,
        }
    }

    /// The built-in kind (`lore_kinds`) an entry must have to be picked.
    pub fn lore_kind(self) -> &'static str {
        match self {
            AffiliationKind::Home => "location",
            AffiliationKind::Faction => "faction",
        }
    }
}

/// A home town or faction: a lore entry the viewer may read, or a text.
#[derive(SimpleObject, Clone, PartialEq, Eq, Debug)]
pub struct ActorAffiliation {
    /// The entry's title as it is now, or the text somebody typed.
    pub text: String,
    pub lore_entry_id: Option<Uuid>,
    pub lore_slug: Option<String>,
}

/// Both of one actor's affiliations, as one viewer may know them.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Belonging {
    pub home_town: Option<ActorAffiliation>,
    pub faction: Option<ActorAffiliation>,
}

impl Belonging {
    fn set(&mut self, kind: AffiliationKind, affiliation: ActorAffiliation) {
        match kind {
            AffiliationKind::Home => self.home_town = Some(affiliation),
            AffiliationKind::Faction => self.faction = Some(affiliation),
        }
    }
}

struct Linked {
    actor_id: Uuid,
    kind: AffiliationKind,
    entry_id: Uuid,
    title: String,
    slug: String,
    hidden: bool,
}

/// Where these actors of one world belong, as far as `viewer` may know. The
/// caller has checked that the viewer may see the actors. A fixed number of
/// queries, however many actors.
pub async fn belonging_pg(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    actor_ids: &[Uuid],
) -> Result<HashMap<Uuid, Belonging>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT f.actor_id, f.kind, f.text, e.id AS "entry_id?", e.title AS "title?",
                  e.slug AS "slug?", e.hidden AS "hidden?"
           FROM world_actor_affiliations f
           JOIN world_actors a ON a.id = f.actor_id
           LEFT JOIN world_lore_entries e
                  ON e.id = f.lore_entry_id AND e.world_id = a.world_id
           WHERE f.actor_id = ANY($1) AND a.world_id = $2"#,
        actor_ids,
        world_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut found: HashMap<Uuid, Belonging> = HashMap::new();
    let mut linked = Vec::new();
    for row in rows {
        let Some(kind) = AffiliationKind::from_db_str(&row.kind) else {
            continue;
        };
        match (row.text, row.entry_id, row.title, row.slug, row.hidden) {
            (Some(text), ..) => found.entry(row.actor_id).or_default().set(
                kind,
                ActorAffiliation {
                    text,
                    lore_entry_id: None,
                    lore_slug: None,
                },
            ),
            (None, Some(entry_id), Some(title), Some(slug), Some(hidden)) => linked.push(Linked {
                actor_id: row.actor_id,
                kind,
                entry_id,
                title,
                slug,
                hidden,
            }),
            _ => {}
        }
    }
    for link in readable(conn, viewer, world_id, linked).await? {
        found.entry(link.actor_id).or_default().set(
            link.kind,
            ActorAffiliation {
                text: link.title,
                lore_entry_id: Some(link.entry_id),
                lore_slug: Some(link.slug),
            },
        );
    }
    Ok(found)
}

/// The links whose entry the viewer may read. An entry that isn't hidden is
/// for the world's members, which somebody copying a shared character, or
/// exporting one from a world they left, need not be.
async fn readable(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
    linked: Vec<Linked>,
) -> Result<Vec<Linked>, sqlx::Error> {
    if linked.is_empty()
        || !(viewer.is_admin
            || require_world_member_pg(conn, viewer.user_id, world_id)
                .await
                .is_ok())
    {
        return Ok(Vec::new());
    }
    let linked = retain_visible_pg(conn, viewer, world_id, linked, |link| LoreVisibility {
        id: link.entry_id,
        hidden: link.hidden,
    })
    .await?;
    let entries: HashSet<Uuid> = linked.iter().map(|link| link.entry_id).collect();
    let taken_down = crate::moderation::taken_down_among_pg(
        conn,
        "world_lore_entry",
        &entries.into_iter().collect::<Vec<_>>(),
    )
    .await?;
    Ok(linked
        .into_iter()
        .filter(|link| !taken_down.contains(&link.entry_id))
        .collect())
}

/// Carries where an actor belongs onto a copy of it, as far as whoever
/// copies may know. Lore stays in its world, so in another world an entry
/// becomes its title. Call it inside the copy's transaction.
pub async fn copy_pg(
    conn: &mut PgConnection,
    by: Uuid,
    source_actor: Uuid,
    new_actor: Uuid,
) -> Result<(), sqlx::Error> {
    let worlds = sqlx::query!(
        r#"SELECT s.world_id AS source, n.world_id AS destination
           FROM world_actors s, world_actors n WHERE s.id = $1 AND n.id = $2"#,
        source_actor,
        new_actor,
    )
    .fetch_one(&mut *conn)
    .await?;
    let Some(belonging) = belonging_pg(
        conn,
        Viewer::caller(by, false),
        worlds.source,
        &[source_actor],
    )
    .await?
    .remove(&source_actor) else {
        return Ok(());
    };
    for (kind, affiliation) in [
        (AffiliationKind::Home, belonging.home_town),
        (AffiliationKind::Faction, belonging.faction),
    ] {
        let Some(affiliation) = affiliation else {
            continue;
        };
        let entry = affiliation
            .lore_entry_id
            .filter(|_| worlds.source == worlds.destination);
        let text = entry.is_none().then(|| tidy(&affiliation.text));
        if text.as_deref() == Some("") {
            continue;
        }
        sqlx::query!(
            "INSERT INTO world_actor_affiliations
                 (actor_id, kind, lore_entry_id, text, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $5)",
            new_actor,
            kind.as_db_str(),
            entry,
            text,
            by,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// One line, single spaces, no longer than [`MAX_TEXT`].
fn tidy(text: &str) -> String {
    let line: String = one_line(text).chars().take(MAX_TEXT).collect();
    line.trim_end().to_owned()
}

/// A typed text on one line with single spaces.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
