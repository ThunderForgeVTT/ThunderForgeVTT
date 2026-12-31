//! `generateImage`'s admission (plan.md, Design): flag → target → prompt
//! rules and refused terms → a connected generator of the requester's →
//! limits and one insert. Every refusal comes before anything is stored.
//!
//! Nothing is ever queued past capacity: `waiting` lasts only until the
//! requester's own worker claims it (30 s at most).

use async_graphql::{Error, ErrorExtensions, Result as GraphQLResult};
use chrono::Utc;
use uuid::Uuid;

use super::jobs::{self, JobRow};
use super::reference_support::{self, ReferenceCapability};
use super::targets::{self, Shape, Target, TargetKind};
use super::{Limits, SILENCE, worker_keys};
use crate::picture_references::ask::{self, Drawing, Prepared};
use crate::settings::features;
use crate::state::AppState;

pub const PROMPT_MAX_CHARS: usize = 2000;
pub const NEGATIVE_PROMPT_MAX_CHARS: usize = 1000;

/// A refusal's code, as GraphQL's `extensions.code`.
pub fn refusal(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(message.into()).extend_with(move |_, ext| ext.set("code", code))
}

/// A refusal that says when to try again.
fn refusal_retry(code: &'static str, message: impl Into<String>, retry_after: i64) -> Error {
    Error::new(message.into()).extend_with(move |_, ext| {
        ext.set("code", code);
        ext.set("retryAfterSeconds", retry_after.max(1));
    })
}

pub fn feature_off() -> Error {
    refusal(
        "FEATURE_OFF",
        "Image generation is switched off on this instance. An administrator can switch image generation on.",
    )
}

pub const NOT_CONNECTED_MESSAGE: &str = "No image generator is connected to your profile. Run ThunderForge's local AI suite and connect it under Profile → Connections.";

/// Who asks.
#[derive(Debug, Clone)]
pub struct Requester {
    pub user_id: Uuid,
    pub is_admin: bool,
    /// The assistant connection, when an assistant asks.
    pub connection_id: Option<Uuid>,
    pub assistant_client: Option<String>,
}

/// What is asked for.
#[derive(Debug, Clone)]
pub struct Request {
    pub target: Target,
    pub prompt: String,
    pub negative_prompt: Option<String>,
    pub shape: Option<Shape>,
    pub seed: Option<i64>,
    /// Spec 129: what it says about reference pictures.
    pub drawing: Drawing,
}

/// The prompt rules: lengths, then the operator's refused terms (whose
/// refusal never says which term).
pub fn check_prompt(prompt: &str, negative: &str, limits: &Limits) -> GraphQLResult<()> {
    let n = prompt.chars().count();
    if n == 0 || n > PROMPT_MAX_CHARS {
        return Err(refusal(
            "PROMPT_INVALID",
            format!("Describe the picture in 1 to {PROMPT_MAX_CHARS} characters"),
        ));
    }
    check_optional_prompt(prompt, negative, limits)
}

/// [`check_prompt`] for words that may be left empty, as a sheet's may.
fn check_optional_prompt(prompt: &str, negative: &str, limits: &Limits) -> GraphQLResult<()> {
    if prompt.chars().count() > PROMPT_MAX_CHARS {
        return Err(refusal(
            "PROMPT_INVALID",
            format!("Describe the picture in at most {PROMPT_MAX_CHARS} characters"),
        ));
    }
    if negative.chars().count() > NEGATIVE_PROMPT_MAX_CHARS {
        return Err(refusal(
            "PROMPT_INVALID",
            format!("What to leave out may be at most {NEGATIVE_PROMPT_MAX_CHARS} characters"),
        ));
    }
    let lower = format!("{} {}", prompt.to_lowercase(), negative.to_lowercase());
    if limits
        .refused_terms
        .iter()
        .any(|t| lower.contains(t.as_str()))
    {
        return Err(refusal(
            "PROMPT_REFUSED",
            "This instance does not allow that description. Describe the picture differently.",
        ));
    }
    Ok(())
}

/// An assistant connected as a character makes pictures for that character
/// only, whoever runs the world: a Game Master's character connection
/// writes as the Game Master, and nothing else holds it to its one
/// character (spec 107 research R6).
pub async fn character_bound(
    state: &AppState,
    connection_id: Option<Uuid>,
    target: &Target,
    world_id: Uuid,
) -> GraphQLResult<()> {
    let Some(connection_id) = connection_id else {
        return Ok(());
    };
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to reach the database"))?;
    let grant = crate::mcp::grant::load_live_grant(&mut conn, connection_id, Utc::now())
        .await
        .map_err(|_| Error::new("Failed to reach the database"))?;
    let Some(world) = grant.as_ref().and_then(|g| g.world(world_id)) else {
        return Err(refusal(
            "FORBIDDEN",
            "This connection does not reach that world",
        ));
    };
    if world.perspective == crate::mcp::grant::Perspective::Character
        && !(matches!(target.kind, TargetKind::Actor | TargetKind::ActorSheet)
            && world.actor_id == Some(target.id))
    {
        return Err(refusal(
            "FORBIDDEN",
            "An assistant connected as a character makes pictures for that character only",
        ));
    }
    Ok(())
}

/// Admits a request, or refuses it. Takes its connections one at a time.
pub async fn admit(state: &AppState, who: &Requester, req: Request) -> GraphQLResult<JobRow> {
    admit_through(state, who, req, None).await
}

/// [`admit`], through a share when `share_id` names one (spec 125): the
/// picture is then made on the sharer's generator, under the share's rules.
pub async fn admit_through(
    state: &AppState,
    who: &Requester,
    req: Request,
    share_id: Option<Uuid>,
) -> GraphQLResult<JobRow> {
    let span = tracing::info_span!(
        target: crate::telemetry::SPAN_TARGET,
        "image_generation.admit",
        outcome = tracing::field::Empty,
    );
    let result =
        tracing::Instrument::instrument(admit_inner(state, who, req, share_id), span.clone()).await;
    match &result {
        Ok(_) => {
            span.record("outcome", "ok");
        }
        Err(e) => {
            span.record("outcome", "refused");
            let code = e
                .extensions
                .as_ref()
                .and_then(|x| x.get("code"))
                .map(|v| v.to_string().trim_matches('"').to_owned())
                .unwrap_or_default();
            super::metrics::refused(&code);
        }
    }
    result
}

async fn admit_inner(
    state: &AppState,
    who: &Requester,
    req: Request,
    share_id: Option<Uuid>,
) -> GraphQLResult<JobRow> {
    // 1. The flag.
    let (on, limits) = super::resolve(state).await.map_err(Error::new)?;
    if !on {
        return Err(feature_off());
    }
    // 2. The target, by exactly its own upload check.
    let world_id = targets::world_of(state, &req.target).await?;
    targets::authorize(state, who.user_id, who.is_admin, &req.target, world_id).await?;
    character_bound(state, who.connection_id, &req.target, world_id).await?;
    // 3. The prompt.
    let prompt = req.prompt.trim().to_owned();
    let negative = req.negative_prompt.unwrap_or_default().trim().to_owned();
    if req.target.kind == TargetKind::ActorSheet {
        // Its short description is enough to draw it from (spec 131).
        check_optional_prompt(&prompt, &negative, &limits)?;
    } else {
        check_prompt(&prompt, &negative, &limits)?;
    }
    if req.seed.is_some_and(|s| s < 0) {
        return Err(refusal("PROMPT_INVALID", "A seed is a whole number from 0"));
    }
    if req.target.is_reference() || req.drawing != Drawing::default() {
        let on = features::flag_on(state, features::PICTURE_REFERENCES)
            .await
            .map_err(Error::new)?;
        if !on {
            return Err(crate::picture_references::ask::feature_off());
        }
    }
    let prepared = {
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to reach the database"))?;
        ask::prepare(&mut conn, who, world_id, &req.target, &prompt, &req.drawing).await?
    };
    if let Some(subject) = &prepared.subject {
        // The generator reads it too, so the operator's terms hold for it.
        check_prompt(subject, "", &limits)?;
    }
    if let Some(words) = prepared.depicted.as_ref().and_then(|d| d.words.as_deref()) {
        check_prompt(words, "", &limits)?;
    }
    // Spec 125: through a share, the share's checks and the sharer's
    // generator, in place of the requester's own.
    if let Some(share_id) = share_id {
        use crate::sharing::admission::{self as shared, Checked};
        if let Checked::Shared(share) =
            shared::check(state, who, share_id, &req.target, world_id).await?
        {
            if !prepared.uses.is_empty() && !shared::paints_from_references(state, &share).await? {
                return Err(ask::generator_without_references());
            }
            let shape = req.shape.unwrap_or_else(|| req.target.default_shape());
            let (width, height) = shape.size();
            let deadline = Utc::now() + chrono::Duration::seconds(limits.timeout_seconds) + SILENCE;
            let inserted = shared::insert(
                state,
                &limits,
                &share,
                shared::Insert {
                    id: Uuid::now_v7(),
                    world_id,
                    who,
                    target: &req.target,
                    prompt: &prompt,
                    negative: &negative,
                    shape,
                    width,
                    height,
                    seed: req.seed,
                    deadline,
                    prepared: &prepared,
                },
            )
            .await?;
            let mut conn = crate::db::acquire(&state.pg)
                .await
                .map_err(|_| Error::new("Failed to reach the database"))?;
            let row = jobs::load(&mut conn, inserted)
                .await
                .map_err(|_| Error::new("Failed to reach the database"))?
                .ok_or_else(|| Error::new("The job was not stored"))?;
            drop(conn);
            super::metrics::references(prepared.uses.iter().map(|u| u.kind));
            if let Some(sharer) = share.sharer_id {
                state.image_generation.wake(sharer);
            }
            return Ok(row);
        }
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to reach the database"))?;
    // 4. One of the requester's own generators, connected now.
    if !worker_keys::any_connected(&mut conn, who.user_id)
        .await
        .map_err(|_| Error::new("Failed to reach the database"))?
    {
        return Err(refusal("NO_GENERATOR_CONNECTED", NOT_CONNECTED_MESSAGE));
    }
    // Spec 129 (FR-013): never painted without what it was asked to use.
    if !prepared.uses.is_empty()
        && reference_support::combine(
            worker_keys::connected_references(&mut conn, who.user_id)
                .await
                .map_err(|_| Error::new("Failed to reach the database"))?
                .iter()
                .map(Option::as_deref),
        ) != Some(ReferenceCapability::Supported)
    {
        return Err(ask::generator_without_references());
    }
    // Spec 116: what the generators that may take it do with "leave out"
    // text, so the answer can already say when it will not be used.
    let support = super::prompt_guidance::combine(
        worker_keys::connected_negative_prompts(&mut conn, who.user_id)
            .await
            .map_err(|_| Error::new("Failed to reach the database"))?
            .iter()
            .map(Option::as_deref),
    )
    .and_then(|c| c.stored());
    // 5. The limits and the insert, under one lock, so two admissions cannot
    //    both take the last slot (on any replica).
    let shape = req.shape.unwrap_or_else(|| req.target.default_shape());
    let (width, height) = shape.size();
    let now = Utc::now();
    let deadline = now + chrono::Duration::seconds(limits.timeout_seconds) + SILENCE;
    let id = Uuid::now_v7();
    let inserted = insert_within_limits(
        &mut conn,
        &limits,
        Insert {
            id,
            world_id,
            who,
            target: &req.target,
            prompt: &prompt,
            negative: &negative,
            shape,
            width,
            height,
            seed: req.seed,
            deadline,
            support,
            prepared: &prepared,
        },
    )
    .await?;
    let row = jobs::load(&mut conn, inserted)
        .await
        .map_err(|_| Error::new("Failed to reach the database"))?
        .ok_or_else(|| Error::new("The job was not stored"))?;
    drop(conn);
    super::metrics::references(prepared.uses.iter().map(|u| u.kind));
    state.image_generation.wake(who.user_id);
    Ok(row)
}

struct Insert<'a> {
    id: Uuid,
    world_id: Uuid,
    who: &'a Requester,
    target: &'a Target,
    prompt: &'a str,
    negative: &'a str,
    shape: Shape,
    width: i32,
    height: i32,
    seed: Option<i64>,
    deadline: chrono::DateTime<Utc>,
    support: Option<&'static str>,
    prepared: &'a Prepared,
}

async fn insert_within_limits(
    conn: &mut sqlx::PgConnection,
    limits: &Limits,
    ins: Insert<'_>,
) -> GraphQLResult<Uuid> {
    let db = |_| Error::new("Failed to reach the database");
    let mut tx = sqlx::Connection::begin(&mut *conn).await.map_err(db)?;
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended('image_generation_admission', 0))")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let user = ins.who.user_id;
    let counts = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM image_generation_jobs
                WHERE requested_by = $1 AND state IN ('waiting', 'running')) AS "in_flight!",
             (SELECT COALESCE(sum(capacity), 0)::bigint FROM local_ai_keys
                WHERE user_id = $1 AND revoked_at IS NULL
                  AND last_seen_at > now() - interval '45 seconds') AS "capacity!",
             (SELECT count(*) FROM image_generation_jobs
                WHERE requested_by = $1 AND counts_against_limit
                  AND created_at > now() - interval '1 day') AS "today_me!",
             (SELECT count(*) FROM image_generation_jobs
                WHERE counts_against_limit AND created_at > now() - interval '1 day') AS "today_all!",
             (SELECT EXTRACT(EPOCH FROM (min(created_at) + interval '1 day' - now()))::bigint
                FROM image_generation_jobs
                WHERE requested_by = $1 AND counts_against_limit
                  AND created_at > now() - interval '1 day') AS "oldest_me",
             (SELECT EXTRACT(EPOCH FROM (min(created_at) + interval '1 day' - now()))::bigint
                FROM image_generation_jobs
                WHERE counts_against_limit AND created_at > now() - interval '1 day') AS "oldest_all""#,
        user
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    if counts.in_flight >= limits.max_in_flight_per_user {
        return Err(refusal_retry(
            "ALREADY_GENERATING",
            "You already have a picture in the making. Wait for it before asking for another.",
            10,
        ));
    }
    if counts.in_flight >= counts.capacity {
        return Err(refusal_retry(
            "GENERATOR_BUSY",
            "Your image generator is busy. Wait for it to finish before asking for another.",
            10,
        ));
    }
    if counts.today_me >= limits.daily_per_user {
        return Err(refusal_retry(
            "DAILY_LIMIT",
            "You have made as many pictures today as this instance allows.",
            counts.oldest_me.unwrap_or(86_400),
        ));
    }
    if counts.today_all >= limits.daily_per_instance {
        return Err(refusal_retry(
            "DAILY_LIMIT",
            "This instance has made as many pictures today as it allows.",
            counts.oldest_all.unwrap_or(86_400),
        ));
    }
    let name = sqlx::query_scalar!(
        "SELECT COALESCE(NULLIF(trim(concat_ws(' ', first_name, last_name)), ''), username)
           AS \"name!\" FROM users WHERE id = $1",
        user
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    sqlx::query!(
        "INSERT INTO image_generation_jobs
           (id, world_id, target_kind, target_id, target_role, requested_by, requested_by_name,
            connection_id, assistant_client, prompt, negative_prompt, shape, width, height,
            seed_requested, state, deadline_at, negative_prompt_support, subject,
            depicted_as, depicted_words, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, 'waiting',
                 $16, $17, $18, $19, $20, $6, $6)",
        ins.id,
        ins.world_id,
        ins.target.kind.as_str(),
        ins.target.id,
        ins.target.role,
        user,
        name,
        ins.who.connection_id,
        ins.who.assistant_client,
        ins.prompt,
        ins.negative,
        ins.shape.as_str(),
        ins.width,
        ins.height,
        ins.seed,
        ins.deadline,
        ins.support,
        ins.prepared.subject,
        ins.prepared.depicted_as(),
        ins.prepared.depicted_words(),
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?;
    ask::store(&mut tx, ins.id, ins.prepared, user)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(ins.id)
}
