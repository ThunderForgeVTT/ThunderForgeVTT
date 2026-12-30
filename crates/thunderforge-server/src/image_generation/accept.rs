//! Using a finished picture: the requester only, re-checked now, through the
//! target's own upload as the accepter (plan.md, Design). Until this runs
//! nothing on the target changes.

use async_graphql::{Error, Result as GraphQLResult};
use uuid::Uuid;

use super::admission::refusal;
use super::candidate;
use super::jobs::{self, JobRow};
use super::targets::{self, Target, TargetKind};
use crate::graphql::mutations_assets::GraphQLCanvasImageAssetKind;
use crate::graphql::mutations_world_images::{GraphQLWorldImage, WorldImageRole};
use crate::graphql::types::{GraphQLActorImage, GraphQLLoreImageAsset};
use crate::picture_references::depicted::Depicted;
use crate::state::AppState;

/// What accepting made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    pub job_id: Uuid,
    pub asset_kind: &'static str,
    pub asset_id: Uuid,
    pub url: String,
    pub thumbnail_url: Option<String>,
    pub attached: bool,
    /// The stored picture's size.
    pub width: i32,
    pub height: i32,
}

/// How long a "Use this" holds the picture before another may take it: far
/// longer than storing one picture takes, so it only frees a dead claim.
const CLAIM_LAPSE: std::time::Duration = std::time::Duration::from_secs(120);

fn db(_: sqlx::Error) -> Error {
    Error::new("Failed to reach the database")
}

/// The requester's job, or `JOB_UNKNOWN` (someone else's job reads the same).
///
/// Spec 124 (R5): a miss is recorded under `path`, and a person past the
/// refusal limit gets the rate-limit answer instead, mine or not.
pub async fn own_job(
    state: &AppState,
    user_id: Uuid,
    job_id: Uuid,
    path: &'static str,
) -> GraphQLResult<JobRow> {
    use crate::connection_refusals::{self as refusals, Kind};
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    refusals::admit(&mut conn, user_id).await.map_err(db)??;
    let job = jobs::load(&mut conn, job_id)
        .await
        .map_err(db)?
        .filter(|j| j.requested_by == Some(user_id));
    match job {
        Some(job) => Ok(job),
        None => {
            let _ = refusals::record(&mut conn, Some(user_id), Kind::LocalAi, path).await;
            Err(refusal("JOB_UNKNOWN", "No such picture"))
        }
    }
}

fn finished_and_fresh(job: &JobRow) -> GraphQLResult<()> {
    if job.state != jobs::FINISHED {
        return Err(refusal(
            if job.state == jobs::EXPIRED {
                "CANDIDATE_EXPIRED"
            } else {
                "JOB_NOT_FINISHED"
            },
            "This picture is not ready to use",
        ));
    }
    if job
        .candidate_expires_at
        .is_none_or(|t| t <= chrono::Utc::now())
    {
        return Err(refusal(
            "CANDIDATE_EXPIRED",
            "This picture was not used within a day and is gone",
        ));
    }
    Ok(())
}

/// Puts the picture where it was asked for.
pub async fn accept(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    connection_id: Option<Uuid>,
    job_id: Uuid,
    confirm_hidden: bool,
) -> GraphQLResult<Accepted> {
    // Spec 124 (R6): whose it is first, so a stranger learns nothing from
    // the guard below, and cannot hold it.
    let job = own_job(state, user_id, job_id, "graphql.acceptGeneratedImage").await?;
    // One "Use this" at a time per picture: a double press would otherwise
    // store it twice. The state check below then refuses the second.
    let hub = state.image_generation.clone();
    let Some(_using) = hub.start_accept(job_id) else {
        return Err(refusal(
            "JOB_NOT_FINISHED",
            "This picture is already being used",
        ));
    };
    finished_and_fresh(&job)?;
    let target = candidate::target_of(&job).ok_or_else(|| Error::new("Unknown target"))?;
    // The person's standing now, not when they asked.
    targets::authorize(state, user_id, is_admin, &target, job.world_id).await?;
    super::admission::character_bound(state, connection_id, &target, job.world_id).await?;
    if target.kind == TargetKind::Scene && target.role.as_deref() == Some("background") {
        // Refuse before anything is stored: the candidate stays usable.
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        crate::graphql::image_assets::refuse_if_in_play(&mut conn, target.id).await?;
    }
    still_has_its_references(state, &job).await?;
    if !confirm_hidden {
        use crate::picture_references::record;
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        if record::hidden_onto_visible(&mut conn, job_id).await? {
            super::metrics::refused("HIDDEN_REFERENCES");
            return Err(record::hidden_refusal());
        }
    }
    // One use across every server process: the hub above only sees this
    // one. A conditional update claims the picture before anything is
    // stored; a second server finds it claimed and is refused. A claim
    // left by a process that died lapses after CLAIM_LAPSE.
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let claimed = sqlx::query_scalar!(
        "UPDATE image_generation_jobs SET accepted_at = now(), updated_at = now()
         WHERE id = $1 AND state = 'finished'
           AND (accepted_at IS NULL OR accepted_at < now() - make_interval(secs => $2))
         RETURNING id",
        job_id,
        CLAIM_LAPSE.as_secs_f64(),
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?;
    drop(conn);
    if claimed.is_none() {
        return Err(refusal(
            "JOB_NOT_FINISHED",
            "This picture is already being used",
        ));
    }
    let stored = async {
        let (bytes, content_type) = candidate::read(state, &job)
            .await
            .map_err(|_| refusal("CANDIDATE_EXPIRED", "This picture is gone"))?;
        store(state, user_id, is_admin, &job, &target, content_type, bytes).await
    }
    .await;
    let accepted = match stored {
        Ok(accepted) => accepted,
        Err(e) => {
            // Nothing was used: give the claim back so it can be tried again.
            if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
                let _ = sqlx::query!(
                    "UPDATE image_generation_jobs SET accepted_at = NULL, updated_at = now()
                     WHERE id = $1 AND state = 'finished'",
                    job_id
                )
                .execute(&mut *conn)
                .await;
            }
            return Err(e);
        }
    };

    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let moved = sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'accepted', asset_kind = $2, asset_id = $3, accepted_at = now(),
             candidate_key = NULL, updated_at = now(), updated_by = $4
         WHERE id = $1 AND state = 'finished'",
        job_id,
        accepted.asset_kind,
        accepted.asset_id,
        user_id,
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?
    .rows_affected();
    drop(conn);
    if moved == 1 {
        super::metrics::job("accepted", None);
        candidate::delete(state, job.candidate_key.as_deref()).await;
    }
    state.image_generation.changed(job_id);
    Ok(accepted)
}

/// Spec 129 (FR-022): a picture painted from a reference its asker may no
/// longer use, or that is gone, is not used either: it fails, says why, and
/// the finished picture goes.
async fn still_has_its_references(state: &AppState, job: &JobRow) -> GraphQLResult<()> {
    use crate::picture_references::{ask, uses};
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let gone = match ask::asker_now(&mut conn, job.requested_by).await? {
        Some(asker) => uses::recheck(&mut conn, asker, job.id).await?.err(),
        None => return Err(refusal("JOB_UNKNOWN", "No such picture")),
    };
    let Some(gone) = gone else {
        return Ok(());
    };
    let message = gone.message();
    // One being stored by another server is left to it.
    let moved = sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'failed', reason_code = $2, reason_message = $3, candidate_key = NULL,
             updated_at = now()
         WHERE id = $1 AND state = 'finished'
           AND (accepted_at IS NULL OR accepted_at < now() - make_interval(secs => $4))",
        job.id,
        thunderforge_imagegen::protocol::REFERENCE_UNAVAILABLE,
        message,
        CLAIM_LAPSE.as_secs_f64(),
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?
    .rows_affected();
    drop(conn);
    if moved == 1 {
        super::metrics::job(
            jobs::FAILED,
            Some(thunderforge_imagegen::protocol::REFERENCE_UNAVAILABLE),
        );
        candidate::delete(state, job.candidate_key.as_deref()).await;
        state.image_generation.changed(job.id);
    }
    super::metrics::refused("REFERENCE_NOT_AVAILABLE");
    Err(refusal("REFERENCE_NOT_AVAILABLE", message))
}

async fn store(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    job: &JobRow,
    target: &Target,
    content_type: String,
    bytes: Vec<u8>,
) -> GraphQLResult<Accepted> {
    match target.kind {
        TargetKind::Actor => {
            let role = target.role.clone().unwrap_or_default();
            let image: GraphQLActorImage =
                crate::graphql::mutations_actor_images::upload_actor_image_impl(
                    state, user_id, is_admin, target.id, role, bytes, None,
                )
                .await
                .map_err(crate::graphql::mutations_actor_images::to_graphql_error)?
                .into();
            Ok(Accepted {
                job_id: job.id,
                asset_kind: "actor_image",
                asset_id: image.asset_id,
                url: image.url,
                thumbnail_url: Some(image.thumbnail_url),
                attached: true,
                width: job.width,
                height: job.height,
            })
        }
        TargetKind::World => {
            let role = target
                .role
                .as_deref()
                .and_then(WorldImageRole::parse)
                .ok_or_else(|| Error::new("Unknown world image role"))?;
            let image: GraphQLWorldImage =
                crate::graphql::mutations_world_images::store_world_image(
                    state,
                    user_id,
                    is_admin,
                    target.id,
                    role,
                    content_type,
                    bytes,
                )
                .await
                .map_err(crate::graphql::mutations_world_images::world_image_error)?
                .into();
            Ok(Accepted {
                job_id: job.id,
                asset_kind: "world_image",
                asset_id: image.id,
                url: image.url,
                thumbnail_url: Some(image.thumb_url),
                attached: true,
                width: image.width,
                height: image.height,
            })
        }
        TargetKind::LoreEntry => {
            let asset: GraphQLLoreImageAsset =
                crate::graphql::mutations_lore_images::upload_lore_image_impl(
                    state,
                    user_id,
                    is_admin,
                    target.id,
                    Some(format!("generated-{}.png", job.id)),
                    content_type,
                    bytes,
                )
                .await
                .map_err(crate::graphql::mutations_lore_images::to_graphql_error)?
                .into();
            let attached = match target.role.as_deref() {
                Some(role) => {
                    set_lore_role(state, user_id, is_admin, target.id, role, asset.id).await?;
                    true
                }
                None => false,
            };
            Ok(Accepted {
                job_id: job.id,
                asset_kind: "lore_image",
                asset_id: asset.id,
                url: asset.url,
                thumbnail_url: Some(asset.thumbnail_url),
                attached,
                width: job.width,
                height: job.height,
            })
        }
        TargetKind::ActorSheet | TargetKind::PlaceView => {
            use crate::picture_references::store::{Owner, approve};
            let owner = if target.kind == TargetKind::ActorSheet {
                let (subject, depicted) = reference_subject(state, job.id).await?;
                Owner::Sheet {
                    actor_id: target.id,
                    subject,
                    depicted,
                }
            } else {
                Owner::View { view_id: target.id }
            };
            // A sheet may have been asked for with no words.
            let words = Some(job.prompt.as_str()).filter(|w| !w.is_empty());
            let version = approve(state, &owner, words, bytes, user_id).await?;
            Ok(Accepted {
                job_id: job.id,
                asset_kind: super::provenance::AssetKind::Reference.as_str(),
                asset_id: version.id,
                url: crate::picture_references::url(version.id),
                thumbnail_url: None,
                attached: true,
                width: version.width,
                height: version.height,
            })
        }
        TargetKind::Scene => {
            let background = target.role.as_deref() == Some("background");
            let kind = if background {
                GraphQLCanvasImageAssetKind::Background
            } else {
                GraphQLCanvasImageAssetKind::Pasted
            };
            let asset = crate::graphql::mutations_assets::upload_canvas_image_impl(
                state,
                user_id,
                job.world_id,
                target.id,
                kind,
                bytes,
            )
            .await
            .map_err(crate::graphql::mutations_assets::to_graphql_error)?;
            if background {
                crate::graphql::image_assets::set_scene_background_impl(
                    state,
                    user_id,
                    is_admin,
                    target.id,
                    asset.asset_id,
                    false,
                )
                .await?;
            }
            Ok(Accepted {
                job_id: job.id,
                asset_kind: "canvas_image",
                asset_id: asset.asset_id,
                url: format!("/api/canvas-assets/{}.webp", asset.asset_id),
                thumbnail_url: None,
                attached: background,
                width: job.width,
                height: job.height,
            })
        }
    }
}

/// The short description a sheet was asked for with, and its answer; one
/// asked for before spec 131 has none.
async fn reference_subject(
    state: &AppState,
    job_id: Uuid,
) -> GraphQLResult<(String, Option<Depicted>)> {
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let row = sqlx::query!(
        "SELECT subject, depicted_as, depicted_words FROM image_generation_jobs WHERE id = $1",
        job_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    let subject = row
        .subject
        .ok_or_else(|| Error::new("The sheet has no short description"))?;
    Ok((
        subject,
        Depicted::from_row(row.depicted_as.as_deref(), row.depicted_words),
    ))
}

async fn set_lore_role(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    entry: Uuid,
    role: &str,
    asset: Uuid,
) -> GraphQLResult<()> {
    use crate::graphql::lore_imagery::{LoreEntryImageryInput, set_lore_entry_imagery_impl};
    use async_graphql::MaybeUndefined;
    let mut input = LoreEntryImageryInput {
        lore_entry_id: entry,
        cover_asset_id: MaybeUndefined::Undefined,
        cover_focal_x: None,
        cover_focal_y: None,
        lead_asset_id: MaybeUndefined::Undefined,
        lead_caption: MaybeUndefined::Undefined,
        drop_cap: None,
    };
    match role {
        "cover" => input.cover_asset_id = MaybeUndefined::Value(asset),
        _ => input.lead_asset_id = MaybeUndefined::Value(asset),
    }
    set_lore_entry_imagery_impl(state, user_id, is_admin, input)
        .await
        .map(|_| ())
        .map_err(crate::graphql::lore_imagery::to_graphql_error)
}

/// Throws a finished picture away.
pub async fn discard(state: &AppState, user_id: Uuid, job_id: Uuid) -> GraphQLResult<JobRow> {
    let job = own_job(state, user_id, job_id, "graphql.discardGeneratedImage").await?;
    if job.state != jobs::FINISHED {
        return Err(refusal(
            "JOB_NOT_FINISHED",
            "Only a finished picture can be discarded",
        ));
    }
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    let moved = sqlx::query!(
        "UPDATE image_generation_jobs
         SET state = 'discarded', candidate_key = NULL, updated_at = now()
         WHERE id = $1 AND state = 'finished'
           AND (accepted_at IS NULL OR accepted_at < now() - make_interval(secs => $2))",
        job_id,
        CLAIM_LAPSE.as_secs_f64(),
    )
    .execute(&mut *conn)
    .await
    .map_err(db)?
    .rows_affected();
    let row = jobs::load(&mut conn, job_id).await.map_err(db)?;
    drop(conn);
    // A "Use this" on any server holds it: storing it wins over throwing it
    // away, or the picture would be on the target with its record discarded.
    if moved == 0 && row.as_ref().is_some_and(|r| r.state == jobs::FINISHED) {
        return Err(refusal("JOB_NOT_FINISHED", "This picture is being used"));
    }
    if moved == 1 {
        super::metrics::job("discarded", None);
        candidate::delete(state, job.candidate_key.as_deref()).await;
    }
    state.image_generation.changed(job_id);
    row.ok_or_else(|| refusal("JOB_UNKNOWN", "No such picture"))
}

/// Stops a waiting or running job.
pub async fn cancel(state: &AppState, user_id: Uuid, job_id: Uuid) -> GraphQLResult<JobRow> {
    own_job(state, user_id, job_id, "graphql.cancelImageGeneration").await?;
    let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
    jobs::cancel(&mut conn, job_id).await.map_err(db)?;
    let row = jobs::load(&mut conn, job_id).await.map_err(db)?;
    drop(conn);
    state.image_generation.changed(job_id);
    row.ok_or_else(|| refusal("JOB_UNKNOWN", "No such picture"))
}
