//! Spec 124 US5 (FR-009–FR-012, research R3): reports about a generated
//! picture, the one door through which an administrator reads its prompt.
//!
//! Anyone who sees an accepted generated picture may report it. While a
//! report is open, an administrator may open the picture's record from it;
//! each opening is a `prompt_viewed` event on the report and an account
//! notice to the person who asked for the picture (the original's, for a
//! copy). Their own tables, not the DMCA log: see research R3.

use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::admission::refusal;
use super::graphql::ImageGeneration;
use super::jobs::{self, JobRow};
use super::targets::TargetKind;
use crate::auth::viewer::Viewer;
use crate::graphql::helpers::{app_state, authenticated_user};
use crate::graphql::image_assets;
use crate::mcp::directive::mcp;
use crate::state::AppState;

/// `picture_report_events.action`, mirrored by its CHECK constraint.
pub mod action {
    pub const REPORTED: &str = "reported";
    pub const PROMPT_VIEWED: &str = "prompt_viewed";
    pub const CLOSED: &str = "closed";
}

const REASON_MAX: usize = 1000;

fn db(_: sqlx::Error) -> Error {
    Error::new("Failed to reach the database")
}

/// The answer for a picture the reporter cannot see, or that does not exist.
fn no_such_picture() -> Error {
    refusal("NOT_FOUND", "No such picture")
}

fn no_such_report() -> Error {
    refusal("NOT_FOUND", "No such open report")
}

fn administrators_only(ctx: &Context<'_>) -> GraphQLResult<Uuid> {
    let user = authenticated_user(ctx)?;
    if user.is_admin {
        Ok(user.user_id)
    } else {
        Err(refusal("FORBIDDEN", "Only an administrator may see this"))
    }
}

/// The picture's address, if `viewer` sees it, read through the same read
/// that shows it to them.
pub async fn picture_url(state: &AppState, viewer: Viewer, job: &JobRow) -> Option<String> {
    let asset = job.asset_id?;
    match job.target_kind.as_str() {
        "actor" => image_assets::actor_images_for(state, viewer, job.target_id)
            .await
            .ok()?
            .into_iter()
            .find(|i| i.asset_id == asset)
            .map(|i| i.url),
        "lore_entry" => image_assets::lore_entry_images_impl(state, viewer, job.target_id)
            .await
            .ok()?
            .into_iter()
            .find(|i| i.id == asset)
            .map(|i| crate::graphql::types::GraphQLLoreImageAsset::from(i).url),
        "world" => {
            let images = image_assets::world_images_for(
                state,
                viewer.user_id,
                viewer.is_admin,
                job.target_id,
            )
            .await
            .ok()?;
            [images.icon, images.header, images.background, images.map]
                .into_iter()
                .flatten()
                .find(|i| i.id == asset)
                .map(|i| i.url)
        }
        "scene" => {
            image_assets::scene_images_impl(state, viewer.user_id, viewer.is_admin, job.target_id)
                .await
                .ok()?
                .into_iter()
                .find(|i| i.id == asset)
                .map(|i| i.url)
        }
        // Spec 129: a reference picture is seen by whoever may change its
        // character or place, and by nobody else.
        "actor_sheet" | "place_view" => {
            let who = crate::picture_references::Caller {
                user_id: viewer.user_id,
                is_admin: viewer.is_admin,
                only_actor: viewer.as_character,
            };
            super::provenance::may_change_reference(state, who, job)
                .await
                .filter(|may| *may)
                .map(|_| crate::picture_references::url(asset))
        }
        _ => None,
    }
}

/// Reports picture `picture_id` (an accepted job's id) for `viewer`: the
/// open report's id. A picture they cannot see answers as no picture.
pub async fn report(
    state: &AppState,
    viewer: Viewer,
    picture_id: Uuid,
    reason: &str,
) -> GraphQLResult<Uuid> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > REASON_MAX {
        return Err(refusal(
            "BAD_USER_INPUT",
            format!("Say why you are reporting it, in at most {REASON_MAX} characters"),
        ));
    }
    let job = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        jobs::load(&mut conn, picture_id).await.map_err(db)?
    };
    let Some(job) = job.filter(|j| j.state == jobs::ACCEPTED) else {
        return Err(no_such_picture());
    };
    if picture_url(state, viewer, &job).await.is_none() {
        return Err(no_such_picture());
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    file(&mut conn, &job, viewer.user_id, reason)
        .await
        .map_err(db)
}

/// Opens a report on `job`, or joins the open one, and records `reason`.
/// No visibility check: [`report`] makes it.
pub async fn file(
    conn: &mut PgConnection,
    job: &JobRow,
    reporter: Uuid,
    reason: &str,
) -> Result<Uuid, sqlx::Error> {
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query!(
        "INSERT INTO picture_reports (id, job_id, world_id) VALUES ($1, $2, $3)
         ON CONFLICT (job_id) WHERE closed_at IS NULL DO NOTHING",
        Uuid::now_v7(),
        job.id,
        job.world_id,
    )
    .execute(&mut *tx)
    .await?;
    let report_id = sqlx::query_scalar!(
        "SELECT id FROM picture_reports WHERE job_id = $1 AND closed_at IS NULL",
        job.id
    )
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO picture_report_events (id, report_id, action, actor_id, reason)
         VALUES ($1, $2, $3, $4, $5)",
        Uuid::now_v7(),
        report_id,
        action::REPORTED,
        reporter,
        reason,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(report_id)
}

/// Who asked for the picture: the job's requester, or for a copy (spec 112
/// FR-019) the requester of the job it was copied from.
async fn requester_of(conn: &mut PgConnection, job_id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"WITH RECURSIVE chain AS (
               SELECT id, requested_by, copied_from, 0 AS depth
               FROM image_generation_jobs WHERE id = $1
               UNION ALL
               SELECT j.id, j.requested_by, j.copied_from, c.depth + 1
               FROM image_generation_jobs j JOIN chain c ON j.id = c.copied_from
               WHERE c.requested_by IS NULL AND c.depth < 32
           )
           SELECT requested_by AS "requested_by!" FROM chain
           WHERE requested_by IS NOT NULL ORDER BY depth LIMIT 1"#,
        job_id
    )
    .fetch_optional(conn)
    .await
}

/// The record of an open report's picture, for `admin`. Records the
/// opening on the report and tells the person who asked for the picture,
/// in one transaction with the reading.
pub async fn open_record(
    state: &AppState,
    admin: Uuid,
    report_id: Uuid,
) -> GraphQLResult<ImageGeneration> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let mut tx = sqlx::Connection::begin(&mut *conn).await.map_err(db)?;
    let open = sqlx::query!(
        "SELECT job_id FROM picture_reports WHERE id = $1 AND closed_at IS NULL FOR UPDATE",
        report_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    .ok_or_else(no_such_report)?;
    let job = jobs::load(&mut tx, open.job_id)
        .await
        .map_err(db)?
        .ok_or_else(|| refusal("NOT_FOUND", "The reported picture no longer exists"))?;
    sqlx::query!(
        "INSERT INTO picture_report_events (id, report_id, action, actor_id)
         VALUES ($1, $2, $3, $4)",
        Uuid::now_v7(),
        report_id,
        action::PROMPT_VIEWED,
        admin,
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    if let Some(person) = requester_of(&mut tx, job.id).await.map_err(db)? {
        let world_name = sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", job.world_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db)?;
        crate::notices::record(
            &mut tx,
            person,
            crate::notices::kind::PROMPT_VIEWED,
            Some(json!({
                "reportId": report_id,
                "pictureId": job.id,
                "worldId": job.world_id,
            })),
            Some(json!({ "worldName": world_name })),
        )
        .await
        .map_err(db)?;
    }
    tx.commit().await.map_err(db)?;
    Ok(ImageGeneration::from(&job))
}

/// Closes an open report: whether it was open.
pub async fn close(state: &AppState, admin: Uuid, report_id: Uuid) -> Result<bool, sqlx::Error> {
    let mut conn = crate::db::acquire(&state.pg).await?;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let closed = sqlx::query!(
        "UPDATE picture_reports SET closed_at = now(), closed_by = $2
         WHERE id = $1 AND closed_at IS NULL",
        report_id,
        admin,
    )
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if closed {
        sqlx::query!(
            "INSERT INTO picture_report_events (id, report_id, action, actor_id)
             VALUES ($1, $2, $3, $4)",
            Uuid::now_v7(),
            report_id,
            action::CLOSED,
            admin,
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(closed)
}

/// One reason a picture was reported. Not who: the administrator handles
/// the picture, not the reporters.
#[derive(SimpleObject, Debug, Clone)]
pub struct PictureReportReason {
    pub reason: String,
    pub at: DateTime<Utc>,
}

/// An open report about a generated picture, for an administrator. No
/// prompt: `imageGenerationRecord(reportId)` opens it, and the person is
/// told.
#[derive(SimpleObject, Debug, Clone)]
pub struct PictureReport {
    pub id: Uuid,
    pub picture_id: Uuid,
    pub world_id: Uuid,
    /// Null once the world is gone.
    pub world_name: Option<String>,
    /// Null once the picture is gone.
    pub target_kind: Option<TargetKind>,
    /// The picture, as an administrator sees it; null once it is gone.
    pub image_url: Option<String>,
    pub opened_at: DateTime<Utc>,
    pub reasons: Vec<PictureReportReason>,
    /// How many times an administrator opened its record.
    pub prompt_views: i32,
}

async fn open_reports(state: &AppState, admin: Uuid) -> GraphQLResult<Vec<PictureReport>> {
    let rows = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        sqlx::query!(
            r#"SELECT r.id, r.job_id, r.world_id, w.name AS "world_name?", r.opened_at,
                      (SELECT count(*) FROM picture_report_events e
                       WHERE e.report_id = r.id AND e.action = 'prompt_viewed') AS "prompt_views!"
               FROM picture_reports r LEFT JOIN worlds w ON w.id = r.world_id
               WHERE r.closed_at IS NULL
               ORDER BY r.opened_at
               LIMIT 200"#
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(db)?
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let (job, reasons) = {
            let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
            let job = jobs::load(&mut conn, row.job_id).await.map_err(db)?;
            let reasons = sqlx::query_as!(
                PictureReportReason,
                r#"SELECT reason AS "reason!", at FROM picture_report_events
                   WHERE report_id = $1 AND action = 'reported' ORDER BY at"#,
                row.id
            )
            .fetch_all(&mut *conn)
            .await
            .map_err(db)?;
            (job, reasons)
        };
        let image_url = match &job {
            Some(job) => picture_url(state, Viewer::caller(admin, true), job).await,
            None => None,
        };
        out.push(PictureReport {
            id: row.id,
            picture_id: row.job_id,
            world_id: row.world_id,
            world_name: row.world_name,
            target_kind: job.as_ref().and_then(|j| TargetKind::parse(&j.target_kind)),
            image_url,
            opened_at: row.opened_at,
            reasons,
            prompt_views: i32::try_from(row.prompt_views).unwrap_or(i32::MAX),
        });
    }
    Ok(out)
}

#[derive(Default)]
pub struct PictureReportQuery;

#[Object]
impl PictureReportQuery {
    /// Administrators: open reports about generated pictures, oldest first.
    async fn picture_reports(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<PictureReport>> {
        let admin = administrators_only(ctx)?;
        open_reports(app_state(ctx)?, admin).await
    }

    /// Administrators: the record of an open report's picture, its
    /// description included. Each opening is recorded on the report, and
    /// the person who asked for the picture is told.
    async fn image_generation_record(
        &self,
        ctx: &Context<'_>,
        report_id: Uuid,
    ) -> GraphQLResult<ImageGeneration> {
        let admin = administrators_only(ctx)?;
        open_record(app_state(ctx)?, admin, report_id).await
    }
}

#[derive(Default)]
pub struct PictureReportMutation;

#[Object]
impl PictureReportMutation {
    /// Report a generated picture to this instance's administrators: one
    /// you can see whose `generated` is true, by its `generatedPictureId`.
    /// Say why in `reason` (at most 1000 characters). Nothing in the world
    /// changes; an administrator looks at it.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn report_generated_picture(
        &self,
        ctx: &Context<'_>,
        picture_id: Uuid,
        reason: String,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let viewer = crate::auth::viewer::reader(ctx)?;
        report(state, viewer, picture_id, &reason).await?;
        Ok(true)
    }

    /// Administrators: close an open picture report. Whether it was open.
    async fn close_picture_report(
        &self,
        ctx: &Context<'_>,
        report_id: Uuid,
    ) -> GraphQLResult<bool> {
        let admin = administrators_only(ctx)?;
        close(app_state(ctx)?, admin, report_id).await.map_err(db)
    }
}
