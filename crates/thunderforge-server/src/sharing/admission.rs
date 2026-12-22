//! Spec 125 (research D9): admitting a picture request through a share.
//!
//! Called by `image_generation::admission` after spec 112's own checks of
//! the target and the prompt (FR-010: those come first). In order: the
//! flag, the share (live, in the target's world, of an image generator, the
//! asker a member: anything else is a probe, answered as a random id), the
//! world's switch, pause, the target scope, the generator online; then,
//! under the admission lock, spec 112's in-flight and daily limits and the
//! share's own daily cap, and one transaction storing the request and its
//! job. Every refusal is recorded in `connection_refusals` (D3): probes
//! count toward spec 124's limit, the share's rule refusals (`share.*`)
//! do not.

use async_graphql::{Error, ErrorExtensions as _, Result as GraphQLResult};
use chrono::Utc;
use sqlx::PgConnection;
use uuid::Uuid;

use super::rules::{self, Ask, CapCheck};
use super::{Approval, ShareRow, kinds, metrics, refusal};
use crate::connection_refusals::{self, Kind};
use crate::image_generation::admission::Requester;
use crate::image_generation::shared::KIND;
use crate::image_generation::targets::{Shape, Target, TargetKind};
use crate::image_generation::{Limits, jobs};
use crate::state::AppState;

/// The probe's answer: a share the asker cannot use reads as no share.
pub const NO_SUCH_SHARED_GENERATOR: &str = "No such shared generator";

/// The path a probe of a share through `generateImage` is recorded under.
pub const PATH_PROBE: &str = "graphql.generateImage.share";

fn db(_: sqlx::Error) -> Error {
    Error::new("Failed to reach the database")
}

fn refusal_retry(code: &'static str, message: impl Into<String>, retry_after: i64) -> Error {
    Error::new(message.into()).extend_with(move |_, ext| {
        ext.set("code", code);
        ext.set("retryAfterSeconds", retry_after.max(1));
    })
}

/// What the share's checks decided.
#[derive(Debug)]
pub enum Checked {
    /// The sharer named their own share: an own request, under spec 112
    /// alone (the sharer is never capped on their own generator).
    Own,
    /// A request through someone else's share, admitted so far.
    Shared(Box<ShareRow>),
}

async fn record(conn: &mut PgConnection, user: Uuid, path: &'static str) {
    let _ = connection_refusals::record(conn, Some(user), Kind::LocalAi, path).await;
}

/// The share's checks before anything is stored.
pub async fn check(
    state: &AppState,
    who: &Requester,
    share_id: Uuid,
    target: &Target,
    world_id: Uuid,
) -> GraphQLResult<Checked> {
    if !super::flag_on(state).await {
        return Err(refusal(
            "FEATURE_OFF",
            "Sharing generators is switched off on this instance.",
        ));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    connection_refusals::admit(&mut conn, who.user_id)
        .await
        .map_err(db)??;
    let share = super::load_share(&mut conn, share_id).await.map_err(db)?;
    let member =
        crate::auth::world_membership::require_world_member_pg(&mut conn, who.user_id, world_id)
            .await
            .is_ok();
    let Some(share) = share.filter(|s| {
        s.live()
            && s.world_id == world_id
            && s.kind == KIND
            && member
            && kinds::kind(&s.kind).is_some()
    }) else {
        record(&mut conn, who.user_id, PATH_PROBE).await;
        return Err(refusal("NOT_FOUND", NO_SUCH_SHARED_GENERATOR));
    };
    if share.sharer_id == Some(who.user_id) {
        return Ok(Checked::Own);
    }
    let allowed = sqlx::query_scalar!(
        "SELECT connection_sharing_allowed FROM worlds WHERE id = $1",
        world_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    if !allowed {
        record(&mut conn, who.user_id, "share.sharing_off").await;
        metrics::request("refused_off");
        return Err(refusal(
            "SHARING_OFF",
            "The Game Master turned sharing off in this world",
        ));
    }
    if share.paused_at.is_some() {
        record(&mut conn, who.user_id, "share.paused").await;
        metrics::request("refused_paused");
        return Err(refusal(
            "SHARE_PAUSED",
            format!("{} paused sharing this generator.", share.sharer_name),
        ));
    }
    let claimed_by_asker = target.kind == TargetKind::Actor
        && claimed_by(&mut conn, who.user_id, world_id, target.id)
            .await
            .map_err(db)?;
    let ask = Ask {
        target_kind: target.kind.as_str(),
        role: target.role.as_deref(),
        claimed_by_asker,
    };
    if let Err(words) = rules::target_allowed(share.targets(), &ask) {
        record(&mut conn, who.user_id, "share.target").await;
        metrics::request("refused_target");
        return Err(refusal("SHARE_TARGET", words));
    }
    let kind = kinds::kind(&share.kind).expect("checked above");
    let (online, _) = kind
        .online(&mut conn, share.connection_id)
        .await
        .map_err(db)?;
    if !online {
        record(&mut conn, who.user_id, "share.offline").await;
        metrics::request("refused_offline");
        return Err(refusal(
            "SHARED_GENERATOR_OFFLINE",
            format!(
                "{}'s generator is not connected right now. Try again when it is.",
                share.sharer_name
            ),
        ));
    }
    Ok(Checked::Shared(Box::new(share)))
}

/// Whether `user` has claimed `actor` in `world`.
pub async fn claimed_by(
    conn: &mut PgConnection,
    user: Uuid,
    world: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM world_actor_claims c
             JOIN world_members m ON m.id = c.world_member_id
             WHERE c.actor_id = $1 AND m.user_id = $2 AND m.world_id = $3) AS "claimed!""#,
        actor,
        user,
        world
    )
    .fetch_one(&mut *conn)
    .await
}

/// What a shared request stores.
pub struct Insert<'a> {
    pub id: Uuid,
    pub world_id: Uuid,
    pub who: &'a Requester,
    pub target: &'a Target,
    pub prompt: &'a str,
    pub negative: &'a str,
    pub shape: Shape,
    pub width: i32,
    pub height: i32,
    pub seed: Option<i64>,
    pub deadline: chrono::DateTime<Utc>,
}

enum Refused {
    AlreadyGenerating,
    DailyMe(i64),
    DailyAll(i64),
    Cap(i64),
}

/// The limits and the insert, under spec 112's admission lock, so two
/// admissions cannot both take the last slot. The job's id.
pub async fn insert(
    state: &AppState,
    limits: &Limits,
    share: &ShareRow,
    ins: Insert<'_>,
) -> GraphQLResult<Uuid> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let stored = insert_within_limits(&mut conn, limits, share, &ins)
        .await
        .map_err(db)?;
    let user = ins.who.user_id;
    match stored {
        Ok(approval) => {
            metrics::request(if approval == Approval::Awaiting {
                "awaiting"
            } else {
                "admitted"
            });
            Ok(ins.id)
        }
        Err(Refused::AlreadyGenerating) => Err(refusal_retry(
            "ALREADY_GENERATING",
            "You already have a picture in the making. Wait for it before asking for another.",
            10,
        )),
        Err(Refused::DailyMe(retry)) => Err(refusal_retry(
            "DAILY_LIMIT",
            "You have made as many pictures today as this instance allows.",
            retry,
        )),
        Err(Refused::DailyAll(retry)) => Err(refusal_retry(
            "DAILY_LIMIT",
            "This instance has made as many pictures today as it allows.",
            retry,
        )),
        Err(Refused::Cap(retry)) => {
            record(&mut conn, user, "share.cap").await;
            metrics::request("refused_cap");
            Err(refusal_retry(
                "SHARE_DAILY_CAP",
                format!(
                    "You have asked {}'s generator for as many pictures today as they allow.",
                    share.sharer_name
                ),
                retry,
            ))
        }
    }
}

async fn insert_within_limits(
    conn: &mut PgConnection,
    limits: &Limits,
    share: &ShareRow,
    ins: &Insert<'_>,
) -> Result<Result<Approval, Refused>, sqlx::Error> {
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended('image_generation_admission', 0))")
        .execute(&mut *tx)
        .await?;
    let user = ins.who.user_id;
    let counts = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM image_generation_jobs
                WHERE requested_by = $1 AND state IN ('waiting', 'running')) AS "in_flight!",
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
    .await?;
    if counts.in_flight >= limits.max_in_flight_per_user {
        return Ok(Err(Refused::AlreadyGenerating));
    }
    if counts.today_me >= limits.daily_per_user {
        return Ok(Err(Refused::DailyMe(counts.oldest_me.unwrap_or(86_400))));
    }
    if counts.today_all >= limits.daily_per_instance {
        return Ok(Err(Refused::DailyAll(counts.oldest_all.unwrap_or(86_400))));
    }
    let counted = sqlx::query_scalar!(
        "SELECT created_at FROM shared_requests
         WHERE share_id = $1 AND asker_id = $2 AND counts
           AND created_at > now() - interval '1 day'",
        share.id,
        user
    )
    .fetch_all(&mut *tx)
    .await?;
    if let CapCheck::Reached {
        retry_after_seconds,
    } = rules::check_cap(share.daily_cap, &counted, Utc::now())
    {
        return Ok(Err(Refused::Cap(retry_after_seconds)));
    }
    let name = sqlx::query_scalar!(
        "SELECT COALESCE(NULLIF(trim(concat_ws(' ', first_name, last_name)), ''), username)
           AS \"name!\" FROM users WHERE id = $1",
        user
    )
    .fetch_one(&mut *tx)
    .await?;
    let approval = rules::approval_for(share.run_mode());
    let request_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO shared_requests
           (id, share_id, world_id, asker_id, asker_name, kind, subject_id, approval,
            created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $4, $4)",
        request_id,
        share.id,
        ins.world_id,
        user,
        name,
        share.kind,
        ins.id,
        approval.as_str(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO image_generation_jobs
           (id, world_id, target_kind, target_id, target_role, requested_by, requested_by_name,
            connection_id, assistant_client, prompt, negative_prompt, shape, width, height,
            seed_requested, state, deadline_at, shared_request_id, shared_by_name, queued_at,
            created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                 $17, $18, $19, now(), $6, $6)",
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
        jobs::WAITING,
        ins.deadline,
        request_id,
        share.sharer_name,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Ok(approval))
}
