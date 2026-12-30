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
use crate::image_generation::reference_support::ReferenceCapability;
use crate::image_generation::shared::KIND;
use crate::image_generation::targets::{Shape, Target, TargetKind};
use crate::image_generation::{Limits, jobs};
use crate::picture_references::ask::{self, Prepared};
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

/// The share's checks before anything is stored, for a picture.
pub async fn check(
    state: &AppState,
    who: &Requester,
    share_id: Uuid,
    target: &Target,
    world_id: Uuid,
) -> GraphQLResult<Checked> {
    let claimed_by_asker = if target.kind == TargetKind::Actor {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        claimed_by(&mut conn, who.user_id, world_id, target.id)
            .await
            .map_err(db)?
    } else {
        false
    };
    let ask = Ask {
        target_kind: target.kind.as_str(),
        role: target.role.as_deref(),
        claimed_by_asker,
    };
    check_share(state, who.user_id, share_id, world_id, KIND, &ask).await
}

/// The share's checks, for a request of any kind (research D4, D9): the
/// flag, the share (live, in the world, of `kind`, the asker a member:
/// anything else is a probe, answered as a random id), the world's switch,
/// pause, the target scope, the connection online.
pub async fn check_share(
    state: &AppState,
    asker: Uuid,
    share_id: Uuid,
    world_id: Uuid,
    kind_name: &str,
    ask: &Ask<'_>,
) -> GraphQLResult<Checked> {
    if !super::flag_on(state).await {
        return Err(refusal(
            "FEATURE_OFF",
            "Sharing generators is switched off on this instance.",
        ));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    connection_refusals::admit(&mut conn, asker)
        .await
        .map_err(db)??;
    let share = super::load_share(&mut conn, share_id).await.map_err(db)?;
    let member = crate::auth::world_membership::require_world_member_pg(&mut conn, asker, world_id)
        .await
        .is_ok();
    let Some((share, kind)) = share
        .filter(|s| s.live() && s.world_id == world_id && s.kind == kind_name && member)
        .and_then(|s| kinds::kind(&s.kind).map(|k| (s, k)))
    else {
        record(&mut conn, asker, PATH_PROBE).await;
        return Err(refusal("NOT_FOUND", NO_SUCH_SHARED_GENERATOR));
    };
    if share.sharer_id == Some(asker) {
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
        record(&mut conn, asker, "share.sharing_off").await;
        metrics::request("refused_off");
        return Err(refusal(
            "SHARING_OFF",
            "The Game Master turned sharing off in this world",
        ));
    }
    if share.paused_at.is_some() {
        record(&mut conn, asker, "share.paused").await;
        metrics::request("refused_paused");
        return Err(refusal(
            "SHARE_PAUSED",
            format!("{} paused sharing this generator.", share.sharer_name),
        ));
    }
    if let Err(words) = rules::target_allowed(share.targets(), ask) {
        record(&mut conn, asker, "share.target").await;
        metrics::request("refused_target");
        return Err(refusal("SHARE_TARGET", words));
    }
    let (online, _) = kind
        .online(&mut conn, share.connection_id)
        .await
        .map_err(db)?;
    if !online {
        record(&mut conn, asker, "share.offline").await;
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

/// Whether the shared generator said it can paint from reference pictures
/// (spec 129): silence is no.
pub async fn paints_from_references(state: &AppState, share: &ShareRow) -> GraphQLResult<bool> {
    let Some(kind) = kinds::kind(&share.kind) else {
        return Ok(false);
    };
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let said = kind
        .references(&mut conn, share.connection_id)
        .await
        .map_err(db)?;
    Ok(ReferenceCapability::of_stored(said.as_deref()) == ReferenceCapability::Supported)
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
    /// Spec 129: its subject, the generator's words, and its references.
    pub prepared: &'a Prepared,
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

/// The asker's name, as their requests are kept.
async fn asker_name(conn: &mut PgConnection, user: Uuid) -> Result<String, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT COALESCE(NULLIF(trim(concat_ws(' ', first_name, last_name)), ''), username)
           AS \"name!\" FROM users WHERE id = $1",
        user
    )
    .fetch_one(&mut *conn)
    .await
}

/// Under the admission lock: the share's per-member daily cap, then the
/// shared request (for `subject_id`), and the sharer told when it waits
/// for them. `Err` is the cap's retry-after, in seconds.
async fn insert_request(
    conn: &mut PgConnection,
    share: &ShareRow,
    asker: Uuid,
    asker_name: &str,
    world_id: Uuid,
    subject_id: Uuid,
) -> Result<Result<(Uuid, Approval), i64>, sqlx::Error> {
    let counted = sqlx::query_scalar!(
        "SELECT created_at FROM shared_requests
         WHERE share_id = $1 AND asker_id = $2 AND counts
           AND created_at > now() - interval '1 day'",
        share.id,
        asker
    )
    .fetch_all(&mut *conn)
    .await?;
    if let CapCheck::Reached {
        retry_after_seconds,
    } = rules::check_cap(share.daily_cap, &counted, Utc::now())
    {
        return Ok(Err(retry_after_seconds));
    }
    let approval = rules::approval_for(share.run_mode());
    let request_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO shared_requests
           (id, share_id, world_id, asker_id, asker_name, kind, subject_id, approval,
            created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $4, $4)",
        request_id,
        share.id,
        world_id,
        asker,
        asker_name,
        share.kind,
        subject_id,
        approval.as_str(),
    )
    .execute(&mut *conn)
    .await?;
    if approval == Approval::Awaiting
        && let Some(sharer) = share.sharer_id
    {
        super::notices::shared_request_waiting(conn, sharer, request_id, world_id, asker_name)
            .await?;
    }
    Ok(Ok((request_id, approval)))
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
    let name = asker_name(&mut tx, user).await?;
    let (request_id, approval) =
        match insert_request(&mut tx, share, user, &name, ins.world_id, ins.id).await? {
            Ok(stored) => stored,
            Err(retry) => return Ok(Err(Refused::Cap(retry))),
        };
    sqlx::query!(
        "INSERT INTO image_generation_jobs
           (id, world_id, target_kind, target_id, target_role, requested_by, requested_by_name,
            connection_id, assistant_client, prompt, negative_prompt, shape, width, height,
            seed_requested, state, deadline_at, shared_request_id, shared_by_name, queued_at,
            subject, depicted_as, depicted_words, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                 $17, $18, $19, now(), $20, $21, $22, $6, $6)",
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
        ins.prepared.subject,
        ins.prepared.depicted_as(),
        ins.prepared.depicted_words(),
    )
    .execute(&mut *tx)
    .await?;
    ask::store(&mut tx, ins.id, ins.prepared, user).await?;
    tx.commit().await?;
    Ok(Ok(approval))
}

/// A request through a share of any kind but the image generator's (whose
/// admission is [`check`] and [`insert`], with spec 112's limits): the
/// same checks, cap and approval, its subject being the request itself
/// (research D4, US6).
pub async fn admit_request(
    state: &AppState,
    asker: Uuid,
    share_id: Uuid,
    world_id: Uuid,
    kind: &str,
    ask: &Ask<'_>,
) -> GraphQLResult<super::SharedRequestRow> {
    let share = match check_share(state, asker, share_id, world_id, kind, ask).await? {
        Checked::Shared(share) => share,
        Checked::Own => {
            return Err(refusal(
                "OWN_SHARE",
                "This is your own connection: use it directly.",
            ));
        }
    };
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let mut tx = sqlx::Connection::begin(&mut *conn).await.map_err(db)?;
    sqlx::query!("SELECT pg_advisory_xact_lock(hashtextextended('image_generation_admission', 0))")
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    let name = asker_name(&mut tx, asker).await.map_err(db)?;
    let stored = insert_request(&mut tx, &share, asker, &name, world_id, Uuid::now_v7())
        .await
        .map_err(db)?;
    let (request_id, approval) = match stored {
        Ok(stored) => stored,
        Err(retry) => {
            drop(tx);
            record(&mut conn, asker, "share.cap").await;
            metrics::request("refused_cap");
            return Err(refusal_retry(
                "SHARE_DAILY_CAP",
                format!(
                    "You have asked {} for as many requests today as they allow.",
                    share.sharer_name
                ),
                retry,
            ));
        }
    };
    tx.commit().await.map_err(db)?;
    metrics::request(if approval == Approval::Awaiting {
        "awaiting"
    } else {
        "admitted"
    });
    super::approval::load_request(&mut conn, request_id)
        .await
        .map_err(db)?
        .ok_or_else(|| Error::new("The request was not stored"))
}
