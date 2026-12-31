//! What a job was asked to paint from (data-model.md,
//! `image_generation_references`).
//!
//! Checked three times (FR-022): [`check`] when it is asked for, and
//! [`recheck`] when a worker takes it and when its picture is accepted. All
//! of it runs on the caller's connection, inside the caller's transaction
//! when there is one.

use async_graphql::Result as GraphQLResult;
use sqlx::PgConnection;
use uuid::Uuid;

use super::depicted::{Depicted, described};
use super::wording::{self, Backdrop, Cast, Painted};
use super::{
    Caller, ENTITY_TYPE, MAX_CHARACTERS, PLACE_KIND, database, may_change_sheet, may_change_views,
    refusal, unavailable,
};

/// What a reference shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, async_graphql::Enum)]
#[graphql(name = "UsedPictureReferenceKind")]
pub enum Kind {
    /// A character, by its sheet.
    Sheet,
    /// A location, by one of its views.
    View,
    /// The character's own portrait, for drawing its sheet.
    Portrait,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Sheet => "sheet",
            Kind::View => "view",
            Kind::Portrait => "portrait",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sheet" => Some(Kind::Sheet),
            "view" => Some(Kind::View),
            "portrait" => Some(Kind::Portrait),
            _ => None,
        }
    }
}

/// One row to be: its place in the list is the "image N" of the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub kind: Kind,
    pub version_id: Option<Uuid>,
    pub version: Option<i32>,
    pub portrait_asset_id: Option<Uuid>,
}

/// A request's references, allowed, with the words that go with them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub painted_prompt: String,
    pub uses: Vec<Use>,
}

fn too_many(message: impl Into<String>) -> async_graphql::Error {
    refusal("TOO_MANY_REFERENCES", message)
}

/// At most three characters and one place, each once (FR-010). Says nothing
/// about whether any of them exists.
fn within_limits(asked: &[(Kind, Uuid)]) -> GraphQLResult<()> {
    let count = |kind| asked.iter().filter(|(k, _)| *k == kind).count();
    if count(Kind::Portrait) > 0 {
        return Err(refusal(
            "BAD_INPUT",
            "Only a character's sheet can start from its portrait",
        ));
    }
    if count(Kind::Sheet) > MAX_CHARACTERS {
        return Err(too_many(format!(
            "A picture can be painted from at most {MAX_CHARACTERS} characters"
        )));
    }
    if count(Kind::View) > 1 {
        return Err(too_many("A picture can be painted from one place only"));
    }
    if asked
        .iter()
        .enumerate()
        .any(|(i, one)| asked[..i].contains(one))
    {
        return Err(too_many("The same reference was asked for twice"));
    }
    Ok(())
}

/// Checks the references a request in `world_id` names, by actor and by view
/// id, and writes the generator's words. Anything the caller cannot use, for
/// any reason, is the one refusal.
pub async fn check(
    conn: &mut PgConnection,
    who: Caller,
    world_id: Uuid,
    asked: &[(Kind, Uuid)],
    words: &str,
) -> GraphQLResult<Checked> {
    within_limits(asked)?;
    let mut cast = Vec::new();
    let mut backdrop = None;
    let mut found: Vec<Use> = Vec::new();
    for &(kind, id) in asked {
        let version = match kind {
            Kind::Sheet => {
                if may_change_sheet(conn, who, id).await?.is_err() {
                    return Err(unavailable());
                }
                let row = sqlx::query!(
                    "SELECT v.id, v.version, a.label, s.subject, s.depicted_as, s.depicted_words
                     FROM actor_reference_sheets s
                     JOIN world_actors a ON a.id = s.actor_id
                     JOIN picture_reference_versions v ON v.id = s.current_version_id
                     WHERE s.actor_id = $1 AND a.world_id = $2 AND v.removed_at IS NULL",
                    id,
                    world_id
                )
                .fetch_optional(&mut *conn)
                .await
                .map_err(database)?
                .ok_or_else(unavailable)?;
                let answer = Depicted::from_row(row.depicted_as.as_deref(), row.depicted_words);
                cast.push(Cast {
                    version_id: row.id,
                    name: row.label,
                    subject: described(&row.subject, answer.as_ref()),
                });
                (row.id, row.version)
            }
            Kind::View => {
                let row = sqlx::query!(
                    "SELECT v.id, v.version, p.name, e.title, e.id AS entry_id
                     FROM lore_place_views p
                     JOIN world_lore_entries e ON e.id = p.lore_entry_id
                     JOIN picture_reference_versions v ON v.id = p.current_version_id
                     WHERE p.id = $1 AND e.world_id = $2 AND e.kind = $3
                       AND v.removed_at IS NULL",
                    id,
                    world_id,
                    PLACE_KIND
                )
                .fetch_optional(&mut *conn)
                .await
                .map_err(database)?
                .ok_or_else(unavailable)?;
                if !may_change_views(conn, who, row.entry_id).await? {
                    return Err(unavailable());
                }
                backdrop = Some(Backdrop {
                    version_id: row.id,
                    place: row.title,
                    view: row.name,
                });
                (row.id, row.version)
            }
            // Refused by the limits.
            Kind::Portrait => return Err(unavailable()),
        };
        if taken_down(conn, version.0).await? {
            return Err(unavailable());
        }
        found.push(Use {
            kind,
            version_id: Some(version.0),
            version: Some(version.1),
            portrait_asset_id: None,
        });
    }
    let Painted { prompt, order } =
        wording::painting(words, &cast, backdrop.as_ref()).map_err(|e| {
            tracing::warn!(error = %e, "picture references: no wording");
            unavailable()
        })?;
    // The words count the pictures; the rows follow them.
    found.sort_by_key(|u| order.iter().position(|id| Some(*id) == u.version_id));
    Ok(Checked {
        painted_prompt: prompt,
        uses: found,
    })
}

/// A sheet started from the character's own portrait (research R10), for
/// someone who may change that character. `subject` as the generator reads
/// it.
pub async fn check_portrait(
    conn: &mut PgConnection,
    actor_id: Uuid,
    subject: &str,
    words: &str,
) -> GraphQLResult<Checked> {
    let asset_id = sqlx::query_scalar!(
        "SELECT asset_id FROM world_actor_images WHERE actor_id = $1 AND role = 'portrait'",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .ok_or_else(|| refusal("BAD_INPUT", "This character has no portrait to start from"))?;
    Ok(Checked {
        painted_prompt: wording::sheet(subject, words, true),
        uses: vec![Use {
            kind: Kind::Portrait,
            version_id: None,
            version: None,
            portrait_asset_id: Some(asset_id),
        }],
    })
}

async fn taken_down(conn: &mut PgConnection, version_id: Uuid) -> GraphQLResult<bool> {
    Ok(
        crate::moderation::effective_status_pg(conn, ENTITY_TYPE, version_id)
            .await
            .map_err(database)?
            .is_some(),
    )
}

/// Writes a job's references, in the job's own transaction.
pub async fn insert(
    conn: &mut PgConnection,
    job_id: Uuid,
    uses: &[Use],
    by: Uuid,
) -> Result<(), sqlx::Error> {
    for (n, one) in uses.iter().enumerate() {
        sqlx::query!(
            "INSERT INTO image_generation_references
                 (job_id, position, kind, version_id, portrait_asset_id, version,
                  created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
            job_id,
            (n + 1) as i16,
            one.kind.as_str(),
            one.version_id,
            one.portrait_asset_id,
            one.version,
            by
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// The places of a job's references, from 1; empty for a job without any.
pub async fn positions(conn: &mut PgConnection, job_id: Uuid) -> Result<Vec<u32>, sqlx::Error> {
    let rows = sqlx::query_scalar!(
        "SELECT position FROM image_generation_references WHERE job_id = $1 ORDER BY position",
        job_id
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(|p| p.unsigned_abs().into()).collect())
}

/// A reference a job can no longer use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gone {
    /// The character's or view's name, for someone who may still change it.
    pub name: Option<String>,
}

impl Gone {
    /// What the job's requester reads (`reference_unavailable`).
    pub fn message(&self) -> String {
        match &self.name {
            Some(name) => format!("The reference picture of {name} is no longer available."),
            None => {
                "A reference picture this was to be painted from is no longer available.".to_owned()
            }
        }
    }
}

/// Checks every reference of a job again: the rights of whoever asked, and
/// that the picture is still there. A replaced picture is still there, and
/// so is one whose entry stopped being a location: the job was asked for
/// before either.
pub async fn recheck(
    conn: &mut PgConnection,
    who: Caller,
    job_id: Uuid,
) -> GraphQLResult<Result<(), Gone>> {
    let rows = sqlx::query!(
        r#"SELECT r.kind, r.version_id, r.portrait_asset_id, j.target_id,
                  v.actor_id AS "actor_id?", a.label AS "label?",
                  p.lore_entry_id AS "lore_entry_id?", p.name AS "view_name?",
                  (v.id IS NOT NULL AND v.removed_at IS NULL
                     AND v.object_deleted_at IS NULL) AS "there!",
                  EXISTS (SELECT 1 FROM world_actor_images i
                          WHERE i.actor_id = j.target_id AND i.role = 'portrait'
                            AND i.asset_id = r.portrait_asset_id) AS "portrait_there!"
           FROM image_generation_references r
           JOIN image_generation_jobs j ON j.id = r.job_id
           LEFT JOIN picture_reference_versions v ON v.id = r.version_id
           LEFT JOIN world_actors a ON a.id = v.actor_id
           LEFT JOIN lore_place_views p ON p.id = v.view_id
           WHERE r.job_id = $1
           ORDER BY r.position"#,
        job_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    for row in rows {
        let (allowed, name, there) = match (row.actor_id, row.lore_entry_id) {
            (Some(actor_id), _) => (
                may_change_sheet(conn, who, actor_id).await?.is_ok(),
                row.label,
                row.there,
            ),
            (None, Some(entry_id)) => (
                may_change_views(conn, who, entry_id).await?,
                row.view_name,
                row.there,
            ),
            // The target's own portrait; or a version deleted with its owner.
            (None, None) => (
                row.portrait_asset_id.is_some()
                    && may_change_sheet(conn, who, row.target_id).await?.is_ok(),
                None,
                row.portrait_there,
            ),
        };
        if !allowed {
            return Ok(Err(Gone { name: None }));
        }
        let down = match row.version_id {
            Some(id) => taken_down(conn, id).await?,
            // A portrait goes down with its character.
            None => crate::moderation::effective_status_pg(conn, "world_actor", row.target_id)
                .await
                .map_err(database)?
                .is_some(),
        };
        if !there || down {
            return Ok(Err(Gone { name }));
        }
    }
    Ok(Ok(()))
}
