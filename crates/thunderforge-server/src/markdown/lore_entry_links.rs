//! Spec 108: the links a lore entry makes, from its text, its secrets and
//! its infobox, each tagged with what a reader must be shown to see it.

use uuid::Uuid;

use super::link_reader::LinkReader;
use super::links::{LinkSource, PreparedLink};

/// Spec 108 (R4): the secret key of a link in a field only whoever runs
/// the world sees. No secret block may use it (keys are letters and
/// digits), so no reveal ever shows it.
pub const GM_ONLY: &str = "~gm";

/// Spec 108: every link a lore entry makes, from its text and its
/// infobox, each tagged with the secret it sits in. Resolved in the
/// writer's view, as every save's links are.
pub async fn lore_entry_links_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    lore_entry_id: Uuid,
    content: &str,
    writer: &LinkReader,
) -> Result<Vec<PreparedLink>, sqlx::Error> {
    use crate::markdown::blocks::{Segment, segments};
    use crate::markdown::links::extract_and_resolve_pg;
    let mut out = Vec::new();
    for segment in segments(content) {
        let (text, key) = match segment {
            Segment::Plain(text) => (text, None),
            Segment::Document { body, .. } => (body, None),
            Segment::Secret { key, body } => (body, Some(key)),
        };
        let (_, links) = extract_and_resolve_pg(conn, world_id, &text, writer).await?;
        out.extend(links.into_iter().map(|mut link| {
            link.secret_key = key.clone();
            link
        }));
    }
    let entry = sqlx::query!(
        "SELECT kind, field_values FROM world_lore_entries WHERE id = $1",
        lore_entry_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(entry) = entry {
        let kind = match entry.kind {
            Some(key) => crate::lore_kinds::kind_in_world_pg(conn, world_id, &key).await?,
            None => None,
        };
        for (_, text, gm_only) in
            crate::lore_kinds::values_with_sight(kind.as_ref(), &entry.field_values)
        {
            let (_, links) = extract_and_resolve_pg(conn, world_id, &text, writer).await?;
            out.extend(links.into_iter().map(|mut link| {
                link.secret_key = gm_only.then(|| GM_ONLY.to_owned());
                link
            }));
        }
    }
    Ok(out)
}

/// Spec 108: stores `lore_entry_links_pg` for the entry, replacing its old
/// links.
pub async fn reindex_lore_entry_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    lore_entry_id: Uuid,
    content: &str,
    writer: &LinkReader,
) -> Result<(), sqlx::Error> {
    let links = lore_entry_links_pg(conn, world_id, lore_entry_id, content, writer).await?;
    crate::markdown::links::replace_links_pg(conn, LinkSource::LoreEntry(lore_entry_id), &links)
        .await
}
