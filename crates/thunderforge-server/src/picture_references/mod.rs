//! Spec 129: a character's approved reference sheet and a location's
//! approved views, which later pictures are painted from.
//!
//! - [`ask`]: what a request says about references, and what its job stores.
//! - [`depicted`]: whether a character is a woman, a man or something else
//!   (spec 131), and how its description says so.
//! - [`graphql`]: a sheet, for the people who may change it.
//! - [`link`]: a link an assistant hands on, fetched once.
//! - [`record`]: what a picture was painted from, for its record.
//! - [`serve`]: the pictures' bytes, to a person and to a worker.
//! - [`store`]: approved pictures and their versions, and the sweep of the
//!   stored objects nothing names any more.
//! - [`uses`]: what a job was asked to use, checked when it is asked for,
//!   when a worker takes it and when its picture is accepted.
//! - [`wording`]: what the generator reads, through `mbr-storyboard`.
//!
//! Only those who may change the owner ever learn that a reference exists
//! (FR-020): whoever may set the character's art, or edit the location's
//! entry. Everyone else gets [`unavailable`], one sentence for every reason
//! (FR-021). Changes write no world event, because those reach players
//! (research R7).
//!
//! Every function takes the connection its caller holds, or takes one
//! itself and drops it before it touches the object store; never two.

use async_graphql::{Error, ErrorExtensions, Result as GraphQLResult};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::actor_imagery::{ImageryRefusal, may_change_actor_imagery_on};
use crate::auth::lore_permissions::effective_lore_permission_on;
use crate::graphql::types::ActorPermissionLevel;
use crate::image_generation::targets::{Target, TargetKind};

pub mod ask;
pub mod copy;
pub mod depicted;
pub mod graphql;
pub mod graphql_views;
pub mod link;
pub mod record;
pub mod serve;
pub mod store;
pub mod takedown;
pub mod uses;
pub mod wording;

#[cfg(test)]
mod generated_tests;
#[cfg(test)]
pub(crate) mod tests;

/// The moderation entity type of a version.
pub const ENTITY_TYPE: &str = "picture_reference";
/// The kind of lore entry that has views.
pub const PLACE_KIND: &str = "location";

/// Most characters one picture is painted from (FR-010).
pub const MAX_CHARACTERS: usize = mbr_storyboard::MAX_CAST;
/// Most views of one location (FR-001).
pub const MAX_VIEWS: i64 = 12;
pub const MAX_SUBJECT: usize = 120;
pub const MAX_NAME: usize = 80;
pub const MAX_WORDS: usize = 2000;

/// The one refusal for a reference that cannot be used, whatever the reason.
pub const UNAVAILABLE_MESSAGE: &str =
    "A character or place you asked for can't be used as a reference.";

pub(crate) fn refusal(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(message.into()).extend_with(move |_, ext| ext.set("code", code))
}

/// Hidden, absent, not theirs, without a picture, taken down or no longer a
/// location: nobody is told which.
pub fn unavailable() -> Error {
    refusal("REFERENCE_NOT_AVAILABLE", UNAVAILABLE_MESSAGE)
}

pub(crate) fn database(e: sqlx::Error) -> Error {
    tracing::warn!(error = %e, "picture references: a query failed");
    Error::new("Failed to reach the database")
}

/// Whose rights are checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caller {
    pub user_id: Uuid,
    pub is_admin: bool,
    /// Set for an assistant connected as one character: it reaches that
    /// character's sheet and nothing else, whoever's connection it is.
    pub only_actor: Option<Uuid>,
}

impl Caller {
    pub fn person(user_id: Uuid, is_admin: bool) -> Self {
        Self {
            user_id,
            is_admin,
            only_actor: None,
        }
    }
}

/// Where the app fetches an approved picture.
pub fn url(version_id: Uuid) -> String {
    format!("/api/picture-references/{version_id}")
}

/// Whether the caller may set this character's art, and so its sheet
/// (FR-003). A character that does not exist reads as one held by another.
pub async fn may_change_sheet(
    conn: &mut PgConnection,
    who: Caller,
    actor_id: Uuid,
) -> GraphQLResult<Result<(), ImageryRefusal>> {
    if who.only_actor.is_some_and(|only| only != actor_id) || !exists(conn, actor_id).await? {
        return Ok(Err(ImageryRefusal::NotHolder));
    }
    may_change_actor_imagery_on(conn, who.user_id, who.is_admin, actor_id).await
}

async fn exists(conn: &mut PgConnection, actor_id: Uuid) -> GraphQLResult<bool> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM world_actors WHERE id = $1) AS "e!""#,
        actor_id
    )
    .fetch_one(conn)
    .await
    .map_err(database)
}

/// Whether the caller may edit this lore entry, and so its views (FR-003).
/// An entry that does not exist is one they may not edit.
pub async fn may_change_views(
    conn: &mut PgConnection,
    who: Caller,
    lore_entry_id: Uuid,
) -> GraphQLResult<bool> {
    if who.only_actor.is_some() {
        return Ok(false);
    }
    let there = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM world_lore_entries WHERE id = $1) AS "e!""#,
        lore_entry_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(database)?;
    if !there {
        return Ok(false);
    }
    let level =
        effective_lore_permission_on(conn, who.user_id, who.is_admin, lore_entry_id).await?;
    Ok(level.rank() >= ActorPermissionLevel::Editor.rank())
}

/// Whether the caller may change what a sheet or view target belongs to. No
/// other target is anyone's to change here.
pub async fn may_change_target(
    conn: &mut PgConnection,
    who: Caller,
    target: &Target,
) -> GraphQLResult<bool> {
    match target.kind {
        TargetKind::ActorSheet => Ok(may_change_sheet(conn, who, target.id).await?.is_ok()),
        TargetKind::PlaceView => {
            let entry = sqlx::query_scalar!(
                "SELECT lore_entry_id FROM lore_place_views WHERE id = $1",
                target.id
            )
            .fetch_optional(&mut *conn)
            .await
            .map_err(database)?;
            match entry {
                Some(entry) => may_change_views(conn, who, entry).await,
                None => Ok(false),
            }
        }
        TargetKind::Actor | TargetKind::LoreEntry | TargetKind::World | TargetKind::Scene => {
            Ok(false)
        }
    }
}

/// Whether an assistant of `user_id` may name this view or approved picture
/// at all: only when the person may change what it shows. Which character a
/// connection is held to is the resolver's to check.
pub async fn may_reach(
    conn: &mut PgConnection,
    user_id: Uuid,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT v.actor_id AS "actor_id?", p.lore_entry_id AS "lore_entry_id?"
           FROM picture_reference_versions v
           LEFT JOIN lore_place_views p ON p.id = v.view_id
           WHERE v.id = $1
           UNION ALL
           SELECT NULL, lore_entry_id FROM lore_place_views WHERE id = $1"#,
        id
    )
    .fetch_optional(&mut *conn)
    .await?;
    // An assistant is never an administrator (`mcp::executor`).
    let who = Caller::person(user_id, false);
    let allowed = match row.map(|r| (r.actor_id, r.lore_entry_id)) {
        Some((Some(actor_id), _)) => may_change_sheet(conn, who, actor_id)
            .await
            .map(|changed| changed.is_ok()),
        Some((None, Some(entry_id))) => may_change_views(conn, who, entry_id).await,
        _ => Ok(false),
    };
    allowed.map_err(|e| sqlx::Error::Protocol(e.message))
}

/// A person's text, trimmed, or `BAD_INPUT` when it is empty or too long.
pub fn text(what: &str, value: &str, max: usize) -> GraphQLResult<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(refusal("BAD_INPUT", format!("{what} can't be empty")));
    }
    if value.chars().count() > max {
        return Err(refusal(
            "BAD_INPUT",
            format!("{what} can't be longer than {max} characters"),
        ));
    }
    Ok(value.to_owned())
}
