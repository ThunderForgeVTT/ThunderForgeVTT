//! Keeping a scene's content fingerprint current.
//!
//! Spec 028 FR-005/FR-006, ADR-052. The server is the authority on what a
//! scene's fingerprint *is*; clients only ever verify against it.
//!
//! The hash itself is computed by `thunderforge_cache_core`, shared with the
//! engine, so the two sides cannot disagree about what a given scene state
//! hashes to. This module's job is narrower: read the scene's rows, hand them
//! to the shared canonical form, and persist the result.

use chrono::Utc;
use thunderforge_cache_core::manifest::{CANONICAL_VERSION, CanonicalEntity, CanonicalSceneState};
use uuid::Uuid;

/// Recompute and store the fingerprint for one scene.
///
/// Called after any change that alters what
/// [`CanonicalSceneState`] covers. Cheap enough to run inline: it is one
/// indexed read plus an upsert, and it must not lag the change that caused
/// it — a stale fingerprint would tell a client its copy is current when it
/// is not, which is the one failure this whole feature must never produce.
///
/// Best-effort by design. A failure here means clients re-fetch a scene they
/// might not have needed to, which is slow rather than wrong, so it must
/// never fail the mutation that triggered it. The alternative — refusing a
/// GM's token move because a derived-data write failed — trades a correctness
/// non-issue for a real one.
pub async fn recompute_scene_fingerprint_pg(
    conn: &mut sqlx::PgConnection,
    scene_id: Uuid,
    user_id: Uuid,
) -> Result<String, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT token_id, x, y, rotation, scale FROM tokens WHERE scene_id = $1",
        scene_id
    )
    .fetch_all(&mut *conn)
    .await?;

    // Unordered on purpose, as above: `CanonicalSceneState::new` sorts.
    let entities: Vec<CanonicalEntity> = rows
        .into_iter()
        .map(|row| CanonicalEntity {
            id: row.token_id,
            x_milli: CanonicalSceneState::quantize(row.x as f32),
            y_milli: CanonicalSceneState::quantize(row.y as f32),
            rotation_milli: CanonicalSceneState::quantize(row.rotation as f32),
            scale_milli: CanonicalSceneState::quantize(row.scale as f32),
        })
        .collect();

    let hash = CanonicalSceneState::new(scene_id, entities)
        .fingerprint()
        .to_hex();
    let now = Utc::now().naive_utc();

    sqlx::query!(
        "INSERT INTO scene_state_fingerprints
             (scene_id, content_hash, canonical_version, computed_at, updated_by)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (scene_id) DO UPDATE SET
             content_hash = EXCLUDED.content_hash,
             canonical_version = EXCLUDED.canonical_version,
             computed_at = EXCLUDED.computed_at,
             updated_by = EXCLUDED.updated_by",
        scene_id,
        hash,
        CANONICAL_VERSION as i32,
        now,
        user_id,
    )
    .execute(&mut *conn)
    .await?;

    Ok(hash)
}

/// Recompute, swallowing failure.
///
/// The form call sites use, so a derived-data problem can never fail the
/// user's actual change. Logged rather than silent, because a fingerprint
/// that stops updating would otherwise present much later as a cache that
/// mysteriously never hits.
pub async fn refresh_scene_fingerprint_pg(
    conn: &mut sqlx::PgConnection,
    scene_id: Uuid,
    user_id: Uuid,
) {
    if let Err(e) = recompute_scene_fingerprint_pg(conn, scene_id, user_id).await {
        tracing::warn!(
            scene_id = %scene_id,
            error = %e,
            "failed to refresh scene fingerprint; clients will re-fetch this scene"
        );
    }
}
