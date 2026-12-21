//! Spec 118's GraphQL (contracts/graphql.md): the D&D Beyond connection and
//! session (never assistant tools, spec 107 FR-029), and the import jobs and
//! actor link (assistant tools under FR-061 and FR-061a).

use async_graphql::{
    Context, Enum, Error, ErrorExtensions as _, InputObject, Json, Object, Result as GraphQLResult,
    SimpleObject,
};
use chrono::{DateTime, Utc};

use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use serde_json::Value;
use uuid::Uuid;

use super::jobs::{self, InsertError, JobRow};
use super::link::{self, Link};
use super::worker::AcceptedReview;
use crate::graphql::helpers::{app_state, authenticated_user};
use crate::image_generation::admission::refusal;
use crate::mcp::directive::mcp;
use crate::secret_sealer::SecretString;
use crate::state::AppState;
use crate::user_credentials::{self, DNDBEYOND_SESSION};

fn db(e: impl std::fmt::Display) -> Error {
    tracing::warn!(error = %e, "D&D Beyond import: database");
    Error::new("Failed to reach the database")
}

/// Both flags: D&D Beyond import needs sheet import (its card's `needs`).
pub async fn require_enabled(state: &AppState) -> GraphQLResult<()> {
    let on = super::enabled(state).await.map_err(Error::new)?
        && crate::settings::flag_on(state, crate::settings::features::SHEET_IMPORT)
            .await
            .map_err(Error::new)?;
    if on {
        Ok(())
    } else {
        Err(refusal(
            "FEATURE_OFF",
            "D&D Beyond import is switched off on this server.",
        ))
    }
}

// ---------------------------------------------------------------- types --

#[derive(SimpleObject, Clone, Debug)]
pub struct DndBeyondSessionStatus {
    pub saved_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    /// D&D Beyond refused it: sign in again and save a new one (FR-123).
    pub refused_at: Option<DateTime<Utc>>,
    /// At most the last 4 characters, masked.
    pub hint: String,
}

#[derive(SimpleObject, Clone, Debug)]
pub struct DndBeyondConnection {
    pub username: Option<String>,
    pub session: Option<DndBeyondSessionStatus>,
    /// Whether this server can store a sign-in at all (a master key is set).
    pub can_store_session: bool,
}

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
pub enum DndBeyondImportState {
    Queued,
    Downloading,
    Parsing,
    ReadyForReview,
    Importing,
    Done,
    Failed,
    Cancelled,
    Expired,
}

impl DndBeyondImportState {
    fn parse(raw: &str) -> Self {
        match raw {
            jobs::QUEUED => Self::Queued,
            jobs::DOWNLOADING => Self::Downloading,
            jobs::PARSING => Self::Parsing,
            jobs::READY_FOR_REVIEW => Self::ReadyForReview,
            jobs::IMPORTING => Self::Importing,
            jobs::DONE => Self::Done,
            jobs::CANCELLED => Self::Cancelled,
            jobs::EXPIRED => Self::Expired,
            _ => Self::Failed,
        }
    }
}

#[derive(SimpleObject, Clone, Debug)]
pub struct DndBeyondImportJob {
    pub id: Uuid,
    pub world_id: Uuid,
    pub actor_id: Option<Uuid>,
    /// The character's D&D Beyond link.
    pub link: String,
    pub state: DndBeyondImportState,
    pub reason_code: Option<String>,
    pub reason_message: Option<String>,
    pub used_session: bool,
    pub import_id: Option<Uuid>,
    pub assistant_client: Option<String>,
    pub created_at: DateTime<Utc>,
    pub state_at: DateTime<Utc>,
    pub review_expires_at: Option<DateTime<Utc>>,
}

impl From<JobRow> for DndBeyondImportJob {
    fn from(row: JobRow) -> Self {
        Self {
            id: row.id,
            world_id: row.world_id,
            actor_id: row.actor_id,
            link: link::canonical_link(row.character_id),
            state: DndBeyondImportState::parse(&row.state),
            reason_code: row.reason_code,
            reason_message: row.reason_message,
            used_session: row.used_session,
            import_id: row.import_id,
            assistant_client: row.assistant_client,
            created_at: row.created_at,
            state_at: row.state_at,
            review_expires_at: row.review_expires_at,
        }
    }
}

/// What the review is made from: the server's own reading of the sheet. The
/// page asks `dndBeyondImportPlan` for the plan, with any corrections.
#[derive(SimpleObject, Clone, Debug)]
pub struct DndBeyondImportReview {
    pub job_id: Uuid,
    pub actor_id: Uuid,
    pub reading: Json<Value>,
    /// The plan's fingerprint with no corrections.
    pub plan_hash: String,
}

#[derive(InputObject, Debug)]
pub struct StartDndBeyondImportInput {
    pub actor_id: Uuid,
    /// A character or sheet link. Omitted: the actor's own link (resync).
    pub link: Option<String>,
}

#[derive(InputObject, Debug)]
pub struct AcceptDndBeyondImportInput {
    pub job_id: Uuid,
    pub plan_hash: String,
    pub corrections: Option<Json<Value>>,
    #[graphql(default)]
    pub overwrite_play_state: Vec<String>,
    #[graphql(default)]
    pub clear_description: bool,
}

// -------------------------------------------------------------- helpers --

/// The assistant connection behind this call, if any.
fn assistant(ctx: &Context<'_>) -> Option<(Uuid, String)> {
    ctx.data_opt::<crate::mcp::grant::McpCall>()
        .map(|c| (c.connection_id, c.client_name.chars().take(120).collect()))
}

/// Spec 118 T037: who an assistant's sheet-import link may be made for: an
/// actor the person may import onto (sheet import on), and FR-061a.
pub async fn require_sheet_link_allowed(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<()> {
    crate::sheet_import::preview::require_may_import(state, user_id, is_admin, actor_id)
        .await
        .map_err(|e| refusal_from_sheet(&e))?;
    require_assistant_may(state, user_id, is_admin, actor_id).await
}

/// FR-061a: a player's assistant works only on that player's own claimed
/// character; a Game Master's assistant on any actor they may import onto.
async fn require_assistant_may(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
) -> GraphQLResult<()> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let world_id = sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", actor_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(db)?
        .ok_or_else(|| refusal("NOT_FOUND", "No such character."))?;
    if crate::auth::world_membership::is_dm_of_world_on(&mut conn, user_id, is_admin, world_id)
        .await
    {
        return Ok(());
    }
    let own = sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM world_actor_claims c
             JOIN world_members m ON m.id = c.world_member_id
             WHERE c.actor_id = $1 AND m.user_id = $2) AS "own!""#,
        actor_id,
        user_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    if own {
        Ok(())
    } else {
        Err(refusal(
            "NOT_ALLOWED",
            "A player's assistant may import only onto that player's own claimed character.",
        ))
    }
}

/// The person's own import, or `NOT_FOUND` (someone else's reads the same).
/// Spec 124 (R5): a miss is recorded, and a person past the refusal limit
/// gets the rate-limit answer instead.
async fn own_job(state: &AppState, user_id: Uuid, job_id: Uuid) -> GraphQLResult<JobRow> {
    use crate::connection_refusals::{self as refusals, Kind};
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    refusals::admit(&mut conn, user_id).await.map_err(db)??;
    let job = jobs::load(&mut conn, job_id)
        .await
        .map_err(db)?
        .filter(|j| j.user_id == user_id);
    match job {
        Some(job) => Ok(job),
        None => {
            let _ = refusals::record(
                &mut conn,
                Some(user_id),
                Kind::DndBeyond,
                "graphql.dndBeyondImportJob",
            )
            .await;
            Err(refusal("NOT_FOUND", "No such import."))
        }
    }
}

pub async fn username_of(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT username FROM dndbeyond_connections WHERE user_id = $1",
        user_id
    )
    .fetch_optional(conn)
    .await
}

async fn connection(state: &AppState, user_id: Uuid) -> GraphQLResult<DndBeyondConnection> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let username = username_of(&mut conn, user_id).await.map_err(db)?;
    drop(conn);
    let session = user_credentials::meta(&state.pg, user_id, DNDBEYOND_SESSION)
        .await
        .map_err(db)?
        .map(|m| DndBeyondSessionStatus {
            saved_at: m.created_at,
            last_used_at: m.last_used_at,
            refused_at: m.refused_at,
            hint: m.hint,
        });
    Ok(DndBeyondConnection {
        username,
        session,
        can_store_session: state.dndbeyond.sealer.is_some(),
    })
}

/// Start an import or a resync. Shared by the mutation and tests.
pub async fn start(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    assistant: Option<(Uuid, String)>,
    input: StartDndBeyondImportInput,
) -> GraphQLResult<JobRow> {
    // A paused world takes no import (spec 051), before anything else is
    // looked at, as `rollBackActor` does.
    refuse_content_if_paused(state, PausableContent::Actor(input.actor_id)).await?;
    require_enabled(state).await?;
    crate::sheet_import::preview::require_may_import(state, user_id, is_admin, input.actor_id)
        .await
        .map_err(|e| refusal_from_sheet(&e))?;
    if assistant.is_some() {
        require_assistant_may(state, user_id, is_admin, input.actor_id).await?;
    }
    let mut tx = state.pg.begin().await.map_err(db)?;
    let actor = sqlx::query!(
        "SELECT world_id, dndbeyond_link FROM world_actors WHERE id = $1",
        input.actor_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(db)?
    .ok_or_else(|| refusal("NOT_FOUND", "No such character."))?;
    let text = match input
        .link
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => text.to_string(),
        None => actor.dndbeyond_link.ok_or_else(|| {
            refusal(
                "NO_LINK",
                "This character has no D&D Beyond link. Paste one to import.",
            )
        })?,
    };
    let parsed = link::parse_link(&text).map_err(|why| refusal("BAD_LINK", why))?;
    let sheet_owner = match &parsed {
        Link::Sheet { username, .. } => username.clone(),
        Link::Character { .. } => username_of(&mut tx, user_id)
            .await
            .map_err(db)?
            .ok_or_else(|| {
                refusal(
                    "NO_USERNAME",
                    "Add your D&D Beyond username on Profile → Connections first.",
                )
            })?,
    };
    let (connection_id, client) = assistant.map_or((None, None), |(c, n)| (Some(c), Some(n)));
    let id = jobs::insert(
        &mut tx,
        &jobs::NewJob {
            user_id,
            world_id: actor.world_id,
            actor_id: Some(input.actor_id),
            new_actor_label: None,
            character_id: parsed.id(),
            sheet_owner,
            assistant_connection_id: connection_id,
            assistant_client: client,
        },
    )
    .await
    .map_err(|e| match e {
        InsertError::TooManyOpen => refusal(
            "TOO_MANY_OPEN",
            "You already have imports in progress. Finish or cancel one first.",
        ),
        InsertError::TooManyThisHour => refusal(
            "RATE_LIMITED",
            "That is as many D&D Beyond imports as this server allows in an hour. Try again later.",
        ),
        InsertError::Db(e) => db(e),
    })?;
    let row = jobs::load(&mut tx, id)
        .await
        .map_err(db)?
        .ok_or_else(|| db("gone"))?;
    tx.commit().await.map_err(db)?;
    state.dndbeyond.wake();
    Ok(row)
}

fn refusal_from_sheet(e: &crate::sheet_import::error::SheetImportError) -> Error {
    let code = e.code();
    let message = e.message();
    Error::new(message).extend_with(move |_, ext| ext.set("code", code.clone()))
}

/// Accept a review. Shared by the mutation and tests.
pub async fn accept(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    assistant: Option<(Uuid, String)>,
    input: AcceptDndBeyondImportInput,
) -> GraphQLResult<JobRow> {
    require_enabled(state).await?;
    let job = own_job(state, user_id, input.job_id).await?;
    let actor_id = job
        .actor_id
        .ok_or_else(|| refusal("NOT_FOUND", "No such character."))?;
    if assistant.is_some() {
        require_assistant_may(state, user_id, is_admin, actor_id).await?;
    }
    if job.state != jobs::READY_FOR_REVIEW {
        return Err(refusal(
            "NOT_READY",
            "This import is not waiting for review.",
        ));
    }
    let review = AcceptedReview {
        plan_hash: input.plan_hash,
        corrections: input.corrections.map(|j| j.0),
        overwrite_play_state: input.overwrite_play_state,
        clear_description: input.clear_description,
    };
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let value = serde_json::to_value(&review).map_err(db)?;
    if !jobs::accept(&mut conn, job.id, &value).await.map_err(db)? {
        return Err(refusal(
            "NOT_READY",
            "This import is not waiting for review.",
        ));
    }
    if let Some((connection_id, client)) = assistant {
        sqlx::query!(
            "UPDATE dndbeyond_import_jobs SET assistant_connection_id = $2, assistant_client = $3
             WHERE id = $1",
            job.id,
            connection_id,
            client
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
    }
    let row = jobs::load(&mut conn, job.id)
        .await
        .map_err(db)?
        .ok_or_else(|| db("gone"))?;
    drop(conn);
    state.dndbeyond.changed(job.id);
    state.dndbeyond.wake();
    Ok(row)
}

/// Spec 119 FR-060: the plan a job waiting for review will apply, made the
/// way `sheetImportPreview` makes it from the job's own reading, so the two
/// agree on the fingerprint. Shared by the query and tests.
pub async fn review_plan(
    state: &AppState,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    from_assistant: bool,
    job_id: Uuid,
    corrections: Option<&Value>,
) -> GraphQLResult<thunderforge_sheet_import::ImportPlan> {
    require_enabled(state).await?;
    let job = own_job(state, user_id, job_id).await?;
    let (jobs::READY_FOR_REVIEW, Some(actor_id), Some(reading)) =
        (job.state.as_str(), job.actor_id, job.reading)
    else {
        return Err(refusal(
            "NOT_READY",
            "This import is not waiting for review.",
        ));
    };
    if from_assistant {
        require_assistant_may(state, user_id, is_admin, actor_id).await?;
    }
    crate::sheet_import::preview::sheet_import_preview_impl(
        state,
        systems_dir,
        user_id,
        is_admin,
        actor_id,
        &reading,
        corrections,
    )
    .await
    .map_err(|e| refusal_from_sheet(&e))
}

/// Each change to one job, ending after a final state (research R5).
pub fn job_updates(
    state: AppState,
    user_id: Uuid,
    job_id: Uuid,
) -> impl futures_util::Stream<Item = GraphQLResult<DndBeyondImportJob>> {
    use futures_util::StreamExt as _;
    let rx = state.dndbeyond.watch(job_id);
    futures_util::stream::unfold(
        (state, rx, None::<(String, DateTime<Utc>)>, false),
        move |(state, mut rx, last, done)| async move {
            if done {
                return None;
            }
            if last.is_some() {
                // Woken by a change here, or look again every few seconds:
                // another server process may have moved it.
                let _ = tokio::time::timeout(std::time::Duration::from_secs(5), rx.changed()).await;
            }
            match own_job(&state, user_id, job_id).await {
                Ok(row) => {
                    let seen = (row.state.clone(), row.updated_at);
                    if last.as_ref() == Some(&seen) {
                        return Some((None, (state, rx, last, false)));
                    }
                    let ended = jobs::is_terminal(&row.state);
                    Some((Some(Ok(row.into())), (state, rx, Some(seen), ended)))
                }
                Err(e) => Some((Some(Err(e)), (state, rx, last, true))),
            }
        },
    )
    .filter_map(|item| async move { item })
}

// -------------------------------------------------------------- queries --

#[derive(Default)]
pub struct DndBeyondQuery;

#[Object]
impl DndBeyondQuery {
    /// The signed-in person's D&D Beyond username and sign-in, as metadata.
    /// Never an assistant's (spec 107 FR-029).
    async fn my_dnd_beyond_connection(
        &self,
        ctx: &Context<'_>,
    ) -> GraphQLResult<DndBeyondConnection> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        connection(state, user.user_id).await
    }

    /// One of the signed-in person's D&D Beyond imports.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn dnd_beyond_import_job(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
    ) -> GraphQLResult<DndBeyondImportJob> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        Ok(own_job(state, user.user_id, job_id).await?.into())
    }

    /// The server's reading of a sheet waiting for review. Ask
    /// `dndBeyondImportPlan` for the plan and its fingerprint.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn dnd_beyond_import_review(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
    ) -> GraphQLResult<DndBeyondImportReview> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let job = own_job(state, user.user_id, job_id).await?;
        match (job.state.as_str(), job.actor_id, job.reading, job.plan_hash) {
            (jobs::READY_FOR_REVIEW, Some(actor_id), Some(reading), Some(plan_hash)) => {
                Ok(DndBeyondImportReview {
                    job_id,
                    actor_id,
                    reading: Json(reading),
                    plan_hash,
                })
            }
            _ => Err(refusal(
                "NOT_READY",
                "This import is not waiting for review.",
            )),
        }
    }

    /// The plan an import waiting for review will apply: what changes, what
    /// it overwrites, what stays in play, what goes to the notes, and the
    /// fingerprint `acceptDndBeyondImport` takes. Corrections change the
    /// plan and its fingerprint exactly as the review's do.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn dnd_beyond_import_plan(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
        corrections: Option<Json<Value>>,
    ) -> GraphQLResult<crate::graphql::mutations_sheet_import::GraphQLSheetImportPlan> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let systems_dir = state.directories.systems_dir.clone();
        let plan = review_plan(
            state,
            &systems_dir,
            user.user_id,
            user.is_admin,
            assistant(ctx).is_some(),
            job_id,
            corrections.as_ref().map(|Json(value)| value),
        )
        .await?;
        Ok((&plan).into())
    }

    /// A character's D&D Beyond link, for someone who may import onto it
    /// (a Game Master, or the player who holds it).
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn actor_dnd_beyond_link(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Option<String>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        require_enabled(state).await?;
        crate::sheet_import::preview::require_may_import(
            state,
            user.user_id,
            user.is_admin,
            actor_id,
        )
        .await
        .map_err(|e| refusal_from_sheet(&e))?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        sqlx::query_scalar!(
            "SELECT dndbeyond_link FROM world_actors WHERE id = $1",
            actor_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(db)
        .map(Option::flatten)
    }

    /// The signed-in person's imports onto one character, newest first.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn actor_dnd_beyond_import_jobs(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
    ) -> GraphQLResult<Vec<DndBeyondImportJob>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        Ok(jobs::for_actor(&mut conn, actor_id, 20)
            .await
            .map_err(db)?
            .into_iter()
            .filter(|j| j.user_id == user.user_id)
            .map(Into::into)
            .collect())
    }
}

// ------------------------------------------------------------ mutations --

#[derive(Default)]
pub struct DndBeyondMutation;

#[Object]
impl DndBeyondMutation {
    /// Save or change the signed-in person's D&D Beyond username.
    async fn set_dnd_beyond_username(
        &self,
        ctx: &Context<'_>,
        username: String,
    ) -> GraphQLResult<DndBeyondConnection> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        require_enabled(state).await?;
        let username = username.trim().to_string();
        if !link::valid_username(&username) {
            return Err(refusal(
                "BAD_USERNAME",
                "A D&D Beyond username is letters, digits, dots, dashes and underscores, at most 64.",
            ));
        }
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        sqlx::query!(
            "INSERT INTO dndbeyond_connections (user_id, username) VALUES ($1, $2)
             ON CONFLICT (user_id) DO UPDATE SET username = $2, updated_at = now()",
            user.user_id,
            username
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
        drop(conn);
        connection(state, user.user_id).await
    }

    /// Remove the D&D Beyond connection, and the sign-in with it (FR-120).
    async fn remove_dnd_beyond_connection(
        &self,
        ctx: &Context<'_>,
    ) -> GraphQLResult<DndBeyondConnection> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let mut tx = user_credentials::begin_as(&state.pg, user.user_id)
            .await
            .map_err(db)?;
        user_credentials::delete_in(&mut tx, user.user_id, DNDBEYOND_SESSION)
            .await
            .map_err(db)?;
        sqlx::query!(
            "DELETE FROM dndbeyond_connections WHERE user_id = $1",
            user.user_id
        )
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        tx.commit().await.map_err(db)?;
        connection(state, user.user_id).await
    }

    /// Save a D&D Beyond sign-in (the `CobaltSession` cookie) for private
    /// characters. Write-only: only metadata comes back (FR-118).
    async fn set_dnd_beyond_session(
        &self,
        ctx: &Context<'_>,
        #[graphql(secret)] value: String,
    ) -> GraphQLResult<DndBeyondConnection> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        require_enabled(state).await?;
        let value = SecretString::from(value);
        if !valid_cookie(&value) {
            return Err(refusal(
                "BAD_SESSION",
                "That does not look like a D&D Beyond CobaltSession value.",
            ));
        }
        let Some(sealer) = state.dndbeyond.sealer.clone() else {
            return Err(refusal(
                "CANNOT_STORE",
                "This server cannot store D&D Beyond sign-ins: its administrator has not set a master key.",
            ));
        };
        user_credentials::save(
            &state.pg,
            sealer.as_ref(),
            user.user_id,
            DNDBEYOND_SESSION,
            &value,
        )
        .await
        .map_err(db)?;
        super::telemetry::session_event("saved");
        connection(state, user.user_id).await
    }

    /// Remove the saved D&D Beyond sign-in.
    async fn remove_dnd_beyond_session(
        &self,
        ctx: &Context<'_>,
    ) -> GraphQLResult<DndBeyondConnection> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        if user_credentials::delete(&state.pg, user.user_id, DNDBEYOND_SESSION)
            .await
            .map_err(db)?
        {
            super::telemetry::session_event("removed");
        }
        connection(state, user.user_id).await
    }

    /// Bring a character in from its D&D Beyond link, or resync it from the
    /// actor's own link. Starts a job; follow it with `dndBeyondImportJob`.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn start_dnd_beyond_import(
        &self,
        ctx: &Context<'_>,
        input: StartDndBeyondImportInput,
    ) -> GraphQLResult<DndBeyondImportJob> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        Ok(
            start(state, user.user_id, user.is_admin, assistant(ctx), input)
                .await?
                .into(),
        )
    }

    /// Accept a review: the import is applied with this plan fingerprint, as
    /// spec 048's apply, and can be rolled back the same way. An assistant
    /// may accept once its person has seen the review (FR-061).
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn accept_dnd_beyond_import(
        &self,
        ctx: &Context<'_>,
        input: AcceptDndBeyondImportInput,
    ) -> GraphQLResult<DndBeyondImportJob> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        Ok(
            accept(state, user.user_id, user.is_admin, assistant(ctx), input)
                .await?
                .into(),
        )
    }

    /// Stop an import before it is applied.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), None))]
    async fn cancel_dnd_beyond_import(
        &self,
        ctx: &Context<'_>,
        job_id: Uuid,
    ) -> GraphQLResult<DndBeyondImportJob> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let job = own_job(state, user.user_id, job_id).await?;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        if !jobs::cancel(&mut conn, job.id).await.map_err(db)? {
            return Err(refusal(
                "NOT_CANCELLABLE",
                "This import has already ended or is being applied.",
            ));
        }
        let row = jobs::load(&mut conn, job.id)
            .await
            .map_err(db)?
            .ok_or_else(|| db("gone"))?;
        drop(conn);
        state.dndbeyond.changed(job.id);
        super::telemetry::job_ended(jobs::CANCELLED, None, row.used_session);
        Ok(row.into())
    }

    /// Set or clear a character's D&D Beyond link (FR-100 to FR-102): a Game
    /// Master, or the player who holds it.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn set_actor_dnd_beyond_link(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        link: Option<String>,
    ) -> GraphQLResult<Option<String>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;
        require_enabled(state).await?;
        crate::sheet_import::preview::require_may_import(
            state,
            user.user_id,
            user.is_admin,
            actor_id,
        )
        .await
        .map_err(|e| refusal_from_sheet(&e))?;
        if assistant(ctx).is_some() {
            require_assistant_may(state, user.user_id, user.is_admin, actor_id).await?;
        }
        let canonical = match link.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(text) => Some(link::canonical_link(
                link::parse_link(text)
                    .map_err(|why| refusal("BAD_LINK", why))?
                    .id(),
            )),
            None => None,
        };
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        sqlx::query!(
            "UPDATE world_actors SET dndbeyond_link = $2 WHERE id = $1",
            actor_id,
            canonical
        )
        .execute(&mut *conn)
        .await
        .map_err(db)?;
        Ok(canonical)
    }
}

/// A cookie value: printable, no separators, a sane length. Never echoed.
fn valid_cookie(value: &SecretString) -> bool {
    use secrecy::ExposeSecret as _;
    let v = value.expose_secret();
    (16..=4096).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b';' | b',' | b'"' | b'\\'))
}

#[cfg(test)]
#[path = "graphql_tests.rs"]
mod tests;
