//! Spec 112's GraphQL (contracts/graphql.md): the person's and the
//! assistant's operations, the worker keys (never tools), and the
//! administrator's views.

use std::time::Duration;

use async_graphql::{
    ComplexObject, Context, Enum, Error, InputObject, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::accept;
use super::admission::{self, Request, Requester, feature_off, refusal};
use super::jobs::{self, JobRow};
use super::prompt_guidance::{self, PromptCapability};
use super::reference_support::{self, ReferenceCapability};
use super::targets::{Shape, Target, TargetKind};
use super::worker_keys::{self, KeyRow};
use crate::graphql::helpers::{app_state, authenticated_user, require_visible_world};
use crate::graphql::mutations_sheet_import::GraphQLUserSummary;
use crate::mcp::directive::mcp;
use crate::picture_references::ask::Drawing;
use crate::picture_references::graphql::{PictureReferenceInput, SuggestedReference, suggested};
use crate::picture_references::record::{self, UsedPictureReference};
use crate::state::AppState;

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum ImageGenerationState {
    Waiting,
    Running,
    Finished,
    Accepted,
    Discarded,
    Expired,
    Failed,
    TimedOut,
    Cancelled,
    Interrupted,
    /// Spec 125: the sharer declined it (`reasonMessage` carries any reason).
    Declined,
    /// Spec 125: no one decided it within a day.
    Lapsed,
}

impl ImageGenerationState {
    pub(crate) fn parse(raw: &str) -> Self {
        match raw {
            jobs::WAITING => Self::Waiting,
            jobs::RUNNING => Self::Running,
            jobs::FINISHED => Self::Finished,
            jobs::ACCEPTED => Self::Accepted,
            jobs::DISCARDED => Self::Discarded,
            jobs::EXPIRED => Self::Expired,
            jobs::FAILED => Self::Failed,
            jobs::TIMED_OUT => Self::TimedOut,
            jobs::CANCELLED => Self::Cancelled,
            jobs::DECLINED => Self::Declined,
            jobs::LAPSED => Self::Lapsed,
            _ => Self::Interrupted,
        }
    }
}

#[derive(InputObject, Debug, Clone)]
pub struct ImageGenerationTargetInput {
    pub kind: TargetKind,
    pub id: Uuid,
    /// Actor: portrait | token. World: icon | header | background | map.
    /// Lore: cover | lead (optional: accepting then also sets it). Scene:
    /// background (optional: accepting then also sets it).
    pub role: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct GenerateImageInput {
    pub target: ImageGenerationTargetInput,
    /// What to draw, 1-2000 characters.
    pub prompt: String,
    /// What to leave out, up to 1000 characters.
    pub negative_prompt: Option<String>,
    /// Defaults by target: portrait→PORTRAIT, token→SQUARE,
    /// cover/header→WIDE, scene background→LANDSCAPE, otherwise SQUARE.
    pub shape: Option<Shape>,
    pub seed: Option<i64>,
    /// Spec 125: a generator shared with the world
    /// (`worldConnectionShares`), to have the picture made on it. The
    /// picture is made on the sharer's computer, which receives the
    /// description to draw it. Null: your own generator.
    pub share_id: Option<Uuid>,
    /// `ACTOR_SHEET` only, and required there: what the character is, in 1
    /// to 120 characters ("a tall woman in dented silver plate").
    pub subject: Option<String>,
    /// `ACTOR_SHEET` only: start from the character's current portrait.
    #[graphql(default)]
    pub from_portrait: bool,
    /// Characters (up to 3) and one place to paint from, so that they look
    /// as they do in their approved pictures. Null or empty: none.
    pub references: Option<Vec<PictureReferenceInput>>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct ImageGenerationTarget {
    pub kind: TargetKind,
    pub id: Uuid,
    pub role: Option<String>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct GeneratedImageAsset {
    /// The job that made it.
    pub id: Uuid,
    /// lore_image | actor_image | world_image | canvas_image
    pub asset_kind: String,
    pub asset_id: Uuid,
    pub url: String,
    pub thumbnail_url: Option<String>,
    /// Whether accepting already put it in the target's role (cover, lead,
    /// scene background, actor or world role).
    pub attached: bool,
    /// The stored picture's size, in pixels.
    pub width: i32,
    pub height: i32,
}

impl From<accept::Accepted> for GeneratedImageAsset {
    fn from(a: accept::Accepted) -> Self {
        Self {
            id: a.job_id,
            asset_kind: a.asset_kind.to_owned(),
            asset_id: a.asset_id,
            url: a.url,
            thumbnail_url: a.thumbnail_url,
            attached: a.attached,
            width: a.width,
            height: a.height,
        }
    }
}

/// The URLs an accepted job's image is served at.
pub fn asset_urls(kind: &str, id: Uuid) -> (String, Option<String>) {
    match kind {
        "actor_image" => (
            format!("/api/actor-assets/{id}"),
            Some(format!("/api/actor-assets/{id}/thumb")),
        ),
        "world_image" => (
            format!("/api/world-assets/{id}"),
            Some(format!("/api/world-assets/{id}/thumb")),
        ),
        "lore_image" => (
            format!("/lore-assets/{id}"),
            Some(format!("/lore-assets/{id}/thumb")),
        ),
        "reference" => (crate::picture_references::url(id), None),
        _ => (format!("/api/canvas-assets/{id}.webp"), None),
    }
}

/// How an image was made. Model label and fingerprint are what the worker
/// reported.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct ImageGeneration {
    pub prompt: String,
    /// The "leave out" text exactly as it was asked.
    pub negative_prompt: String,
    /// True: the model used the "leave out" text. False: it was not passed
    /// on, because the model ignores it. Null: none was given, or it is not
    /// known (a generator that did not say, or a picture from before this
    /// was recorded).
    pub negative_prompt_used: Option<bool>,
    /// Spec 125: whose generator made it, when it was made through a share.
    pub shared_by: Option<String>,
    #[graphql(skip)]
    pub worker_name: Option<String>,
    #[graphql(skip)]
    pub local_ai_key_id: Option<Uuid>,
    pub model_label: Option<String>,
    pub workflow_fingerprint: Option<String>,
    pub seed: Option<i64>,
    pub width: i32,
    pub height: i32,
    pub requested_by_name: String,
    pub assistant_client: Option<String>,
    pub created_at: DateTime<Utc>,
    #[graphql(skip)]
    pub requested_by_id: Option<Uuid>,
    #[graphql(skip)]
    pub job_id: Uuid,
}

#[ComplexObject]
impl ImageGeneration {
    /// The approved pictures it was painted from, in their order. Which
    /// character or place each shows is for whoever may change it.
    async fn references(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<UsedPictureReference>> {
        used_references(ctx, self.job_id).await
    }

    /// The generator that made it. For a picture made through a share, only
    /// the generator's owner sees which of their machines it was.
    async fn worker_name(&self, ctx: &Context<'_>) -> GraphQLResult<Option<String>> {
        if self.shared_by.is_none() {
            return Ok(self.worker_name.clone());
        }
        let (Some(key), Ok(user)) = (self.local_ai_key_id, authenticated_user(ctx)) else {
            return Ok(None);
        };
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to reach the database"))?;
        let owns = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM local_ai_keys WHERE id = $1 AND user_id = $2) AS "owns!""#,
            key,
            user.user_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to reach the database"))?;
        Ok(owns.then(|| self.worker_name.clone()).flatten())
    }

    /// Null once the account is gone.
    async fn requested_by(&self, ctx: &Context<'_>) -> GraphQLResult<Option<GraphQLUserSummary>> {
        let Some(id) = self.requested_by_id else {
            return Ok(None);
        };
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to reach the database"))?;
        match crate::sheet_import::records::person_pg(&mut conn, id).await {
            Ok(person) => Ok(Some(person.into())),
            Err(sqlx::Error::RowNotFound) => Ok(None),
            Err(_) => Err(Error::new("Failed to reach the database")),
        }
    }
}

impl From<&JobRow> for ImageGeneration {
    fn from(job: &JobRow) -> Self {
        Self {
            prompt: job.prompt.clone(),
            negative_prompt: job.negative_prompt.clone(),
            negative_prompt_used: prompt_guidance::used(
                &job.negative_prompt,
                job.negative_prompt_support.as_deref(),
            ),
            shared_by: job.shared_by_name.clone(),
            worker_name: job.worker_name.clone(),
            local_ai_key_id: job.local_ai_key_id,
            model_label: job.model_label.clone(),
            workflow_fingerprint: job.workflow_fingerprint.clone(),
            seed: job.seed_used.or(job.seed_requested),
            width: job.width,
            height: job.height,
            requested_by_name: job.requested_by_name.clone(),
            assistant_client: job.assistant_client.clone(),
            created_at: job.created_at,
            requested_by_id: job.requested_by,
            job_id: job.id,
        }
    }
}

/// What a job was painted from, as the reader may see it. Being an
/// administrator adds nothing (spec 124 R3).
async fn used_references(
    ctx: &Context<'_>,
    job_id: Uuid,
) -> GraphQLResult<Vec<UsedPictureReference>> {
    let who = Requester {
        is_admin: false,
        ..requester(ctx)?
    };
    let mut conn = crate::db::acquire(&app_state(ctx)?.pg).await.map_err(db)?;
    record::of_job_for(&mut conn, &who, job_id).await
}

/// Spec 125: a job made through a share, as its asker sees it.
#[derive(SimpleObject, Debug, Clone)]
pub struct SharedRequestForAsker {
    pub approval: crate::sharing::graphql::SharedRequestApproval,
    pub sharer_name: String,
    pub decline_reason: Option<String>,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(complex)]
pub struct ImageGenerationJob {
    pub id: Uuid,
    pub world_id: Uuid,
    pub target: ImageGenerationTarget,
    pub state: ImageGenerationState,
    /// The worker's latest stage while RUNNING: queued_locally | sampling |
    /// uploading.
    pub stage: Option<String>,
    pub reason_code: Option<String>,
    pub reason_message: Option<String>,
    pub shape: Shape,
    pub width: i32,
    pub height: i32,
    pub created_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    /// For the requester's browser, while FINISHED.
    pub candidate_url: Option<String>,
    pub candidate_expires_at: Option<DateTime<Utc>>,
    /// Once ACCEPTED.
    pub asset: Option<GeneratedImageAsset>,
    pub generation: ImageGeneration,
    /// Set when the "leave out" text is not used (the model that makes it
    /// ignores it), saying so and what to do instead. Pass it on.
    pub notice: Option<String>,
    #[graphql(skip)]
    pub shared_request_id: Option<Uuid>,
}

#[ComplexObject]
impl ImageGenerationJob {
    /// The approved pictures it is painted from, in their order.
    async fn references(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<UsedPictureReference>> {
        used_references(ctx, self.id).await
    }

    /// It is painted from a character or place that players can't see, and
    /// players would see it on its target. Tell the person before accepting:
    /// `acceptGeneratedImage` then needs `confirmHidden: true`.
    async fn hidden_references(&self, ctx: &Context<'_>) -> GraphQLResult<bool> {
        let mut conn = crate::db::acquire(&app_state(ctx)?.pg).await.map_err(db)?;
        record::hidden_onto_visible(&mut conn, self.id).await
    }

    /// Spec 125: set when it was asked of a generator shared with the
    /// world: whose, and whether it waits for their approval.
    async fn shared_request(
        &self,
        ctx: &Context<'_>,
    ) -> GraphQLResult<Option<SharedRequestForAsker>> {
        let Some(id) = self.shared_request_id else {
            return Ok(None);
        };
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        let row = sqlx::query!(
            "SELECT r.approval, r.decline_reason, s.sharer_name
             FROM shared_requests r JOIN connection_shares s ON s.id = r.share_id
             WHERE r.id = $1",
            id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(db)?;
        Ok(row.map(|r| SharedRequestForAsker {
            approval: crate::sharing::Approval::parse(&r.approval)
                .unwrap_or(crate::sharing::Approval::Stopped)
                .into(),
            sharer_name: r.sharer_name,
            decline_reason: r.decline_reason,
        }))
    }
}

impl From<JobRow> for ImageGenerationJob {
    fn from(job: JobRow) -> Self {
        let state = ImageGenerationState::parse(&job.state);
        let asset = match (job.asset_kind.as_deref(), job.asset_id) {
            (Some(kind), Some(id)) => {
                let (url, thumbnail_url) = asset_urls(kind, id);
                Some(GeneratedImageAsset {
                    id: job.id,
                    asset_kind: kind.to_owned(),
                    asset_id: id,
                    url,
                    thumbnail_url,
                    attached: job.target_role.is_some(),
                    width: job.width,
                    height: job.height,
                })
            }
            _ => None,
        };
        let finished = state == ImageGenerationState::Finished;
        let notice = prompt_guidance::notice(
            &job.negative_prompt,
            job.negative_prompt_support.as_deref(),
            job.model_label.as_deref(),
        );
        Self {
            id: job.id,
            world_id: job.world_id,
            target: ImageGenerationTarget {
                kind: TargetKind::parse(&job.target_kind).unwrap_or(TargetKind::World),
                id: job.target_id,
                role: job.target_role.clone(),
            },
            state,
            stage: job.stage.clone(),
            reason_code: job.reason_code.clone(),
            reason_message: job.reason_message.clone(),
            shape: Shape::parse(&job.shape).unwrap_or(Shape::Square),
            width: job.width,
            height: job.height,
            created_at: job.created_at,
            finished_at: job.finished_at,
            candidate_url: finished.then(|| super::candidate::url(job.id)),
            candidate_expires_at: if finished {
                job.candidate_expires_at
            } else {
                None
            },
            generation: ImageGeneration::from(&job),
            asset,
            notice,
            shared_request_id: job.shared_request_id,
        }
    }
}

#[derive(SimpleObject, Debug, Clone)]
pub struct ImageGenerationStatus {
    /// True when the flag is on and one of the caller's generators is
    /// connected.
    pub available: bool,
    /// FEATURE_OFF | NO_GENERATOR_CONNECTED when not available.
    pub reason: Option<String>,
    /// What to tell the person when not available.
    pub message: Option<String>,
    pub model_label: Option<String>,
    /// What the connected generators do with a "leave out" description
    /// (`negativePrompt` on `generateImage`): HONOURED (used), IGNORED (not
    /// used, so do not send it), UNKNOWN (a generator did not say; it is
    /// sent and may be ignored). Null when none is connected.
    pub negative_prompt: Option<PromptCapability>,
    /// How to steer the picture when "leave out" text is IGNORED: follow
    /// these when writing the prompt. Empty otherwise.
    pub prompt_tips: Vec<String>,
    /// Whether the connected generators can paint from reference pictures
    /// (`references` on `generateImage`); UNKNOWN is treated as no. Null when
    /// none is connected.
    pub references: Option<ReferenceCapability>,
    pub shapes: Vec<Shape>,
    pub remaining_today: i32,
    pub in_flight: i32,
    /// Spec 125: the generators the caller may ask in this world: their own
    /// (`shareId` null) and those shared with it, each with its state.
    pub generators: Vec<crate::sharing::graphql::GeneratorChoice>,
    /// Spec 129: what a picture of the `target` asked about is best painted
    /// from; pass them as `references` to `generateImage`. Empty without a
    /// `target`, and for one with no approved reference picture.
    pub suggested_references: Vec<SuggestedReference>,
}

#[derive(SimpleObject, Debug, Clone)]
pub struct LocalAiKey {
    pub id: Uuid,
    pub name: String,
    pub connected: bool,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub reported_model_label: Option<String>,
    pub reported_version: Option<String>,
    /// What its model does with "leave out" text, as it last said; null
    /// until it has said hello.
    pub reported_negative_prompt: Option<PromptCapability>,
    /// Whether it can paint from reference pictures, as it last said; null
    /// until it has said hello.
    pub references: Option<ReferenceCapability>,
    pub created_at: DateTime<Utc>,
    /// Whose generator it is: filled for the administrator's view only.
    pub owner_name: Option<String>,
}

impl LocalAiKey {
    pub(crate) fn from_row(row: KeyRow, owner_name: Option<String>) -> Self {
        let said_hello = row.reported_version.is_some();
        Self {
            reported_negative_prompt: said_hello
                .then(|| PromptCapability::of_stored(row.reported_negative_prompt.as_deref())),
            references: said_hello
                .then(|| ReferenceCapability::of_stored(row.reported_references.as_deref())),
            connected: row.connected(Utc::now()),
            id: row.id,
            name: row.name,
            last_seen_at: row.last_seen_at,
            reported_model_label: row.reported_model_label,
            reported_version: row.reported_version,
            created_at: row.created_at,
            owner_name,
        }
    }
}

#[derive(SimpleObject, Debug, Clone)]
pub struct CreatedLocalAiKey {
    pub key: LocalAiKey,
    /// Shown once.
    pub secret: String,
}

/// How many pictures one world asked for on one day, by outcome: the
/// administrator's view outside a report (spec 124 FR-011).
#[derive(SimpleObject, Debug, Clone)]
pub struct ImageGenerationCount {
    pub world_id: Uuid,
    pub world_name: String,
    /// The day, UTC, as YYYY-MM-DD.
    pub day: String,
    /// Where those pictures ended (or are now).
    pub outcome: ImageGenerationState,
    pub count: i32,
}

fn db(_: sqlx::Error) -> Error {
    Error::new("Failed to reach the database")
}

pub(crate) fn requester(ctx: &Context<'_>) -> GraphQLResult<Requester> {
    let user = authenticated_user(ctx)?;
    let call = ctx.data_opt::<crate::mcp::grant::McpCall>();
    Ok(Requester {
        user_id: user.user_id,
        is_admin: user.is_admin,
        connection_id: call.map(|c| c.connection_id),
        assistant_client: call.map(|c| c.client_name.chars().take(120).collect()),
    })
}

/// The status a world's Generate buttons follow.
pub async fn status(state: &AppState, user_id: Uuid) -> GraphQLResult<ImageGenerationStatus> {
    let (on, limits) = super::resolve(state).await.map_err(Error::new)?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let counts = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM image_generation_jobs
                WHERE requested_by = $1 AND state IN ('waiting', 'running')) AS "in_flight!",
             (SELECT count(*) FROM image_generation_jobs
                WHERE requested_by = $1 AND counts_against_limit
                  AND created_at > now() - interval '1 day') AS "today!""#,
        user_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    let model = worker_keys::connected_model(&mut conn, user_id)
        .await
        .map_err(db)?;
    let connected = worker_keys::any_connected(&mut conn, user_id)
        .await
        .map_err(db)?;
    let negative_prompt = prompt_guidance::combine(
        worker_keys::connected_negative_prompts(&mut conn, user_id)
            .await
            .map_err(db)?
            .iter()
            .map(Option::as_deref),
    );
    let references = reference_support::combine(
        worker_keys::connected_references(&mut conn, user_id)
            .await
            .map_err(db)?
            .iter()
            .map(Option::as_deref),
    );
    let prompt_tips = if negative_prompt == Some(PromptCapability::Ignored) {
        prompt_guidance::TIPS.map(str::to_owned).to_vec()
    } else {
        Vec::new()
    };
    let (reason, message) = if !on {
        (
            Some("FEATURE_OFF"),
            Some("Image generation is switched off on this instance."),
        )
    } else if !connected {
        (
            Some("NO_GENERATOR_CONNECTED"),
            Some(admission::NOT_CONNECTED_MESSAGE),
        )
    } else {
        (None, None)
    };
    Ok(ImageGenerationStatus {
        available: reason.is_none(),
        reason: reason.map(str::to_owned),
        message: message.map(str::to_owned),
        model_label: model,
        negative_prompt,
        prompt_tips,
        references,
        shapes: Shape::ALL.to_vec(),
        remaining_today: (limits.daily_per_user - counts.today).clamp(0, i64::from(i32::MAX))
            as i32,
        in_flight: counts.in_flight as i32,
        generators: Vec::new(),
        suggested_references: Vec::new(),
    })
}

const PATH_JOB: &str = "graphql.imageGenerationJob";
const PATH_JOB_UPDATED: &str = "graphql.imageGenerationJobUpdated";

/// The requester's job, after waiting up to `wait` for it to change from
/// what the caller last `seen` (its state and stage). A caller who says
/// nothing of that is told of a finished picture at once: it may have
/// finished since they last asked.
pub async fn job_after_wait(
    state: &AppState,
    user_id: Uuid,
    job_id: Uuid,
    wait: Duration,
    seen: Option<&(String, Option<String>)>,
) -> GraphQLResult<JobRow> {
    let first = accept::own_job(state, user_id, job_id, PATH_JOB).await?;
    let news = match seen {
        Some((state, stage)) => first.state != *state || first.stage != *stage,
        None => first.state == jobs::FINISHED,
    };
    if wait.is_zero() || news || jobs::is_terminal(&first.state) {
        return Ok(first);
    }
    let mut watch = state.image_generation.watch(job_id);
    let until = tokio::time::Instant::now() + wait;
    loop {
        let left = until.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            return accept::own_job(state, user_id, job_id, PATH_JOB).await;
        }
        let _ = tokio::time::timeout(left.min(Duration::from_secs(1)), watch.changed()).await;
        let now = accept::own_job(state, user_id, job_id, PATH_JOB).await?;
        if now.state != first.state || now.stage != first.stage {
            return Ok(now);
        }
    }
}

/// `imageGenerationJobUpdated`: each change, ending after a terminal state.
pub fn job_updates(
    state: AppState,
    user_id: Uuid,
    job_id: Uuid,
) -> impl futures_util::Stream<Item = GraphQLResult<ImageGenerationJob>> {
    futures_util::stream::unfold(
        (state, None::<(String, Option<String>)>, false),
        move |(state, last, done)| async move {
            if done {
                return None;
            }
            let row = match &last {
                None => accept::own_job(&state, user_id, job_id, PATH_JOB_UPDATED).await,
                Some(_) => {
                    job_after_wait(&state, user_id, job_id, super::CLAIM_WAIT, last.as_ref()).await
                }
            };
            match row {
                Ok(row) => {
                    let seen = (row.state.clone(), row.stage.clone());
                    if last.as_ref() == Some(&seen) {
                        // Nothing changed in the wait: emit nothing, look again.
                        return Some((None, (state, Some(seen), false)));
                    }
                    let ended = jobs::is_terminal(&row.state);
                    Some((Some(Ok(row.into())), (state, Some(seen), ended)))
                }
                Err(e) => Some((Some(Err(e)), (state, last, true))),
            }
        },
    )
    .filter_map(|item| async move { item })
}

use futures_util::StreamExt as _;

#[derive(Default)]
pub struct ImageGenerationQuery;

#[Object]
impl ImageGenerationQuery {
    /// Whether the signed-in person can generate pictures in this world now:
    /// image generation is switched on and one of their own local AI suites
    /// is connected. When not, `reason` and `message` say why; pass the
    /// message on. Never generates anything. Check `negativePrompt` before
    /// generating: when it is IGNORED, send no `negativePrompt` to
    /// `generateImage` (it would not be used) and follow `promptTips`: name
    /// what should be visible, use framing to keep things out of view, and
    /// never write "no X", which the model may read as "X". Give `target` to
    /// learn its `suggestedReferences`, and pass those to `generateImage`.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn image_generation_status(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        target: Option<ImageGenerationTargetInput>,
    ) -> GraphQLResult<ImageGenerationStatus> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        require_visible_world(state, user.user_id, user.is_admin, world_id).await?;
        let mut status = status(state, user.user_id).await?;
        crate::sharing::graphql::add_generators(state, user.user_id, world_id, &mut status).await?;
        if let Some(target) = target {
            status.suggested_references =
                suggested(state, &requester(ctx)?, world_id, &target).await?;
        }
        Ok(status)
    }

    /// One picture job you started with `generateImage`. Pass
    /// `waitSeconds: 25` to wait for it to change (it returns at once when
    /// it does). Poll until `state` is FINISHED, then `acceptGeneratedImage`
    /// to use it; FAILED, TIMED_OUT, CANCELLED and INTERRUPTED are final,
    /// with `reasonMessage` saying why. To look at a finished picture
    /// before using it, ask `imageCandidateLink` for a link.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn image_generation_job(
        &self,
        ctx: &Context<'_>,
        id: Uuid,
        #[graphql(default = 0)] wait_seconds: i32,
    ) -> GraphQLResult<ImageGenerationJob> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let wait = Duration::from_secs(wait_seconds.clamp(0, 25) as u64);
        Ok(job_after_wait(state, user.user_id, id, wait, None)
            .await?
            .into())
    }

    /// The signed-in person's pictures in the making, or finished and not
    /// yet used, in one world.
    async fn my_image_generation_jobs(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<ImageGenerationJob>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        Ok(jobs::open_for(&mut conn, user.user_id, world_id)
            .await
            .map_err(db)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// The signed-in person's connected generators (worker keys).
    async fn my_local_ai_keys(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<LocalAiKey>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        Ok(worker_keys::list(&mut conn, user.user_id)
            .await
            .map_err(db)?
            .into_iter()
            .map(|k| LocalAiKey::from_row(k, None))
            .collect())
    }

    /// Administrators: how many pictures were asked for, by world, outcome
    /// and day (UTC), over the last `days`. Never who asked, through what,
    /// or what for: a picture's record opens only from a report about it
    /// (`pictureReports`, spec 124).
    async fn image_generations(
        &self,
        ctx: &Context<'_>,
        world_id: Option<Uuid>,
        #[graphql(default = 30)] days: i32,
    ) -> GraphQLResult<Vec<ImageGenerationCount>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        if !user.is_admin {
            return Err(refusal("FORBIDDEN", "Only an administrator may see this"));
        }
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        let rows = sqlx::query!(
            r#"SELECT j.world_id, w.name AS world_name,
                      to_char(j.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD') AS "day!",
                      j.state, count(*) AS "count!"
               FROM image_generation_jobs j JOIN worlds w ON w.id = j.world_id
               WHERE ($1::uuid IS NULL OR j.world_id = $1)
                 AND j.created_at >= now() - make_interval(days => $2)
               GROUP BY j.world_id, w.name, 3, j.state
               ORDER BY 3 DESC, w.name, j.state
               LIMIT 1000"#,
            world_id,
            days.clamp(1, 366),
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|r| ImageGenerationCount {
                world_id: r.world_id,
                world_name: r.world_name,
                day: r.day,
                outcome: ImageGenerationState::parse(&r.state),
                count: i32::try_from(r.count).unwrap_or(i32::MAX),
            })
            .collect())
    }

    /// Administrators: every connected generator, with its owner's name.
    /// Never a secret.
    async fn connected_local_ai_suites(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<LocalAiKey>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        if !user.is_admin {
            return Err(refusal("FORBIDDEN", "Only an administrator may see this"));
        }
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        Ok(worker_keys::list_all(&mut conn)
            .await
            .map_err(db)?
            .into_iter()
            .map(|(k, owner)| LocalAiKey::from_row(k, Some(owner)))
            .collect())
    }
}

#[derive(Default)]
pub struct ImageGenerationMutation;

#[Object]
impl ImageGenerationMutation {
    /// Start generating one picture for a lore entry, character, world or
    /// scene you may upload images to. It is made on the signed-in person's
    /// own local AI suite, and returns a job at once. Then call
    /// `imageGenerationJob` with `waitSeconds: 25` until it is FINISHED, and
    /// `acceptGeneratedImage` to use it (nothing changes until you accept).
    /// If refused GENERATOR_BUSY or ALREADY_GENERATING, wait
    /// `retryAfterSeconds` before trying again; do not start several at
    /// once. If refused NO_GENERATOR_CONNECTED, pass on its message (how to
    /// connect their local AI suite); do not retry. `negativePrompt` (what
    /// to leave out) is used only when `imageGenerationStatus.negativePrompt`
    /// is HONOURED (or UNKNOWN); otherwise it is kept on the record but not
    /// sent, and the job's `notice` says so: pass that on.
    /// So that a character looks the same as before, pass the
    /// `suggestedReferences` of `imageGenerationStatus` as `references`
    /// unless the person says otherwise. A target of `ACTOR_SHEET` (`id` is
    /// the character's) draws the reference sheet itself; one of
    /// `PLACE_VIEW` (`id` is the view's, from `placeViews`) draws a view of
    /// a location, and `prompt` becomes the view's words once accepted.
    /// Show either to the person (`imageCandidateLink`) and get their yes
    /// before you accept it: every later picture is painted from it. If
    /// `referencesNotice` says the reference pictures would go to someone
    /// else's computer, tell the person before you ask.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn generate_image(
        &self,
        ctx: &Context<'_>,
        input: GenerateImageInput,
    ) -> GraphQLResult<ImageGenerationJob> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        let target = Target::new(input.target.kind, input.target.id, input.target.role)?;
        let job = admission::admit_through(
            state,
            &who,
            Request {
                target,
                prompt: input.prompt,
                negative_prompt: input.negative_prompt,
                shape: input.shape,
                seed: input.seed,
                drawing: Drawing {
                    subject: input.subject,
                    from_portrait: input.from_portrait,
                    references: input
                        .references
                        .unwrap_or_default()
                        .iter()
                        .map(PictureReferenceInput::asked)
                        .collect(),
                },
            },
            input.share_id,
        )
        .await?;
        Ok(job.into())
    }

    /// Stop a picture in the making. Its generator is told at its next beat
    /// and stops only that picture.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn cancel_image_generation(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
    ) -> GraphQLResult<ImageGenerationJob> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        Ok(accept::cancel(state, user.user_id, job_id).await?.into())
    }

    /// Use a finished picture. For a character or world role, and for a lore
    /// or scene target asked for with a role, it is in place
    /// (`attached: true`). Otherwise attach it: lore with
    /// `setLoreEntryImagery`, a scene with `setSceneBackground`. A sheet or
    /// view becomes the approved one. When the job says `hiddenReferences`,
    /// tell the person first and pass `confirmHidden: true`.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn accept_generated_image(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
        #[graphql(default)] confirm_hidden: bool,
    ) -> GraphQLResult<GeneratedImageAsset> {
        let state = app_state(ctx)?;
        let who = requester(ctx)?;
        Ok(accept::accept(
            state,
            who.user_id,
            who.is_admin,
            who.connection_id,
            job_id,
            confirm_hidden,
        )
        .await?
        .into())
    }

    /// Throw a finished picture away. Nothing on its target changes.
    #[graphql(directive = mcp::apply("images:generate".to_owned(), None))]
    async fn discard_generated_image(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
    ) -> GraphQLResult<ImageGenerationJob> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        Ok(accept::discard(state, user.user_id, job_id).await?.into())
    }

    /// Connect a generator: a worker key for the signed-in person's own
    /// local AI suite, shown once.
    async fn create_local_ai_key(
        &self,
        ctx: &Context<'_>,
        name: String,
    ) -> GraphQLResult<CreatedLocalAiKey> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        if !crate::settings::features::flag_on(state, crate::settings::features::IMAGE_GENERATION)
            .await
            .unwrap_or(false)
        {
            return Err(feature_off());
        }
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        match worker_keys::create(&mut conn, user.user_id, &name)
            .await
            .map_err(db)?
        {
            Ok((row, secret)) => Ok(CreatedLocalAiKey {
                key: LocalAiKey::from_row(row, None),
                secret,
            }),
            Err(refused) => Err(refusal(refused.code(), refused.message())),
        }
    }

    /// Disconnect a generator. Pictures it was making end as interrupted.
    async fn revoke_local_ai_key(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        let ended = worker_keys::revoke(&mut conn, user.user_id, id)
            .await
            .map_err(db)?;
        drop(conn);
        match ended {
            Some(jobs) => {
                for job in jobs {
                    state.image_generation.changed(job);
                }
                Ok(true)
            }
            None => {
                // Spec 124 (R5): someone else's key reads as none, recorded.
                if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
                    let _ = crate::connection_refusals::record(
                        &mut conn,
                        Some(user.user_id),
                        crate::connection_refusals::Kind::LocalAi,
                        "graphql.revokeLocalAiKey",
                    )
                    .await;
                }
                Err(refusal("NOT_FOUND", "No such generator"))
            }
        }
    }
}
