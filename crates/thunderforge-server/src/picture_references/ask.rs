//! What a request for a picture says about references, turned into what its
//! job stores: the generator's words and the pictures they count
//! (contracts/graphql.md, `GenerateImageInput`).

use async_graphql::{Error, Result as GraphQLResult};
use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

use super::depicted::{self, Depicted, described};
use super::uses::{self, Checked, Kind, Use};
use super::{Caller, MAX_SUBJECT, database, refusal, wording};
use crate::image_generation::admission::Requester;
use crate::image_generation::targets::{Target, TargetKind};
use crate::mcp::grant::{Perspective, load_live_grant};

/// The part of a request that is about references.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawing {
    /// Who a sheet shows, in a few words.
    pub subject: Option<String>,
    /// Whether that is a woman, a man or something else (spec 131).
    pub depicted: depicted::Asked,
    /// A sheet started from the character's own portrait.
    pub from_portrait: bool,
    /// Characters (by actor) and one place (by view) to paint from.
    pub references: Vec<(Kind, Uuid)>,
}

/// What the job stores for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prepared {
    pub subject: Option<String>,
    /// The answer a sheet will carry beside its short description.
    pub depicted: Option<Depicted>,
    /// Set when the generator reads other words than the person wrote.
    pub painted_prompt: Option<String>,
    pub uses: Vec<Use>,
}

impl Prepared {
    pub fn depicted_as(&self) -> Option<&'static str> {
        self.depicted.as_ref().map(|d| d.depicted_as.as_str())
    }

    pub fn depicted_words(&self) -> Option<&str> {
        self.depicted.as_ref()?.words.as_deref()
    }
}

pub const WITHOUT_REFERENCES_MESSAGE: &str = "No connected image generator can paint from reference pictures. Ask again without them, or connect one that can.";

/// No generator that could take the job can use what it carries (FR-013).
pub fn generator_without_references() -> Error {
    refusal("GENERATOR_WITHOUT_REFERENCES", WITHOUT_REFERENCES_MESSAGE)
}

/// The feature is behind its own switch, off unless an administrator says.
pub fn feature_off() -> Error {
    refusal(
        "FEATURE_OFF",
        "Consistent pictures are switched off on this instance. An administrator can switch them on.",
    )
}

/// Whose rights a request runs under: an assistant connected as a character
/// reaches that character only.
pub(super) async fn caller(
    conn: &mut PgConnection,
    who: &Requester,
    world_id: Uuid,
) -> GraphQLResult<Caller> {
    let mut caller = Caller::person(who.user_id, who.is_admin);
    if let Some(connection_id) = who.connection_id {
        let grant = load_live_grant(conn, connection_id, Utc::now())
            .await
            .map_err(|_| Error::new("Failed to reach the database"))?;
        match grant.as_ref().and_then(|g| g.world(world_id)) {
            Some(world) if world.perspective != Perspective::Character => {}
            // A character's connection, or one that no longer reaches the
            // world: never more than the one character.
            world => {
                caller.only_actor = Some(world.and_then(|w| w.actor_id).unwrap_or_else(Uuid::nil));
            }
        }
    }
    Ok(caller)
}

fn bad(message: impl Into<String>) -> Error {
    refusal("BAD_INPUT", message)
}

/// Checks what was asked for, for someone already allowed to make a picture
/// of `target` in `world_id`, and writes the generator's words (research R5).
pub async fn prepare(
    conn: &mut PgConnection,
    who: &Requester,
    world_id: Uuid,
    target: &Target,
    words: &str,
    asked: &Drawing,
) -> GraphQLResult<Prepared> {
    let subject = asked.subject.as_deref().map(str::trim);
    if target.kind != TargetKind::ActorSheet && (subject.is_some() || asked.from_portrait) {
        return Err(bad(
            "Only a character's reference sheet has a short description or starts from a portrait",
        ));
    }
    if target.kind != TargetKind::ActorSheet && asked.depicted != depicted::Asked::default() {
        return Err(bad(
            "Only a character's reference sheet says whether the character is a woman, a man or something else",
        ));
    }
    if target.is_reference() && !asked.references.is_empty() {
        return Err(bad("A reference picture is drawn on its own"));
    }
    match target.kind {
        TargetKind::ActorSheet => {
            let subject = subject
                .filter(|s| (1..=MAX_SUBJECT).contains(&s.chars().count()))
                .ok_or_else(|| {
                    bad(format!(
                        "Describe the character in 1 to {MAX_SUBJECT} characters"
                    ))
                })?;
            let depicted = asked.depicted.required()?;
            let said = described(subject, Some(&depicted));
            let (painted_prompt, uses) = if asked.from_portrait {
                let Checked {
                    painted_prompt,
                    uses,
                } = uses::check_portrait(conn, target.id, &said, words).await?;
                (painted_prompt, uses)
            } else {
                (wording::sheet(&said, words, false), Vec::new())
            };
            Ok(Prepared {
                subject: Some(subject.to_owned()),
                depicted: Some(depicted),
                painted_prompt: Some(painted_prompt),
                uses,
            })
        }
        TargetKind::PlaceView => Ok(Prepared {
            painted_prompt: Some(wording::view(words)),
            ..Prepared::default()
        }),
        _ if asked.references.is_empty() => Ok(Prepared::default()),
        _ => {
            let caller = caller(conn, who, world_id).await?;
            let checked = uses::check(conn, caller, world_id, &asked.references, words).await?;
            Ok(Prepared {
                painted_prompt: Some(checked.painted_prompt),
                uses: checked.uses,
                ..Prepared::default()
            })
        }
    }
}

/// Stores what [`prepare`] made on a job just inserted, in its transaction.
/// (The subject and the answer go in with the job.)
pub async fn store(
    conn: &mut PgConnection,
    job_id: Uuid,
    prepared: &Prepared,
    by: Uuid,
) -> Result<(), sqlx::Error> {
    if let Some(painted) = &prepared.painted_prompt {
        sqlx::query!(
            "UPDATE image_generation_jobs SET painted_prompt = $2 WHERE id = $1",
            job_id,
            painted
        )
        .execute(&mut *conn)
        .await?;
    }
    uses::insert(conn, job_id, &prepared.uses, by).await
}

/// Whoever asked for a job, as they stand now; nobody once their account is
/// gone.
pub async fn asker_now(
    conn: &mut PgConnection,
    user_id: Option<Uuid>,
) -> GraphQLResult<Option<Caller>> {
    let Some(user_id) = user_id else {
        return Ok(None);
    };
    let is_admin = sqlx::query_scalar!("SELECT is_admin FROM users WHERE id = $1", user_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(database)?;
    Ok(is_admin.map(|is_admin| Caller::person(user_id, is_admin)))
}
