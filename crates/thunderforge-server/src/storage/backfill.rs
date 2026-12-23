//! Spec 028 T125 (FR-005): backfill `content_hash` for canvas image assets
//! written before the column existed.
//!
//! ## Why this can be a background job at all
//!
//! A NULL `content_hash` is not a broken row. Every read of the column
//! already treats NULL as "the client must fetch this" — see
//! `graphql/queries/world_sync_plan.rs` and
//! `thunderforge_cache_core::delta::compute_plan` — so an un-backfilled
//! asset is *correct*, merely *wasteful*: the client refetches bytes it
//! could have recognised it already held. Nothing observable breaks while
//! this job is halfway done, which is precisely what lets it run behind
//! live traffic instead of blocking a release.
//!
//! ## What the work actually is
//!
//! Sized against the dev database on 2026-08-28: 413 `Background` rows,
//! ~1432 MB, average 3.5 MB, largest 13 MB, left behind by the map-import
//! bug fixed in `4ea412e` (nothing has accrued since — the upload path in
//! `graphql/mutations_assets.rs` has always written a hash). The bytes are
//! only in object storage, so the only way to learn their digest is to
//! read all 1.4 GB back out of RustFS. That is why this is paced: one
//! object at a time, a small batch per tick, never a single sweep
//! competing with real requests.
//!
//! ## Safety properties
//!
//! - **Resumable.** Each row is hashed and written on its own, so stopping
//!   anywhere — crash, deploy, SIGKILL — leaves the database consistent.
//!   The next start simply finds fewer NULLs.
//! - **Idempotent.** The UPDATE is guarded by `content_hash IS NULL`, so a
//!   second run (or two servers running at once) can only ever fill a hole,
//!   never overwrite a hash somebody else already computed.
//! - **Never invents a value.** The hash is always
//!   `Fingerprint::of_bytes` over the bytes actually read back from
//!   storage, via the same `thunderforge_cache_core` entry point the upload
//!   path uses. If the two ever disagreed, every backfilled asset would
//!   fail the client's integrity check forever and become permanently
//!   unfetchable, so they share one implementation rather than two that
//!   look alike.
//! - **Tolerates missing objects.** An object that cannot be read — gone
//!   from storage, permission denied, truncated — leaves its row NULL (the
//!   safe value) and the run moves on. A restart retries it, in case
//!   storage was repaired in between.

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::state::AppState;
use crate::storage::rustfs::{RustFsConfig, read_object};

/// Candidates fetched per cycle. Small on purpose: the loop is a trickle
/// behind live traffic, not a migration.
const BATCH_SIZE: i64 = 8;

/// Pause between two object reads. At ~3.5 MB average this holds the job
/// to a few MB/s of storage reads — a rounding error next to a single
/// player loading a scene.
const PAUSE_BETWEEN_ASSETS: std::time::Duration = std::time::Duration::from_millis(500);

/// Pause between batches, on top of the per-asset pause.
const PAUSE_BETWEEN_BATCHES: std::time::Duration = std::time::Duration::from_secs(5);

/// One asset needing a hash: its id and where its bytes live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackfillCandidate {
    pub asset_id: Uuid,
    pub storage_path: String,
}

/// What happened to one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillOutcome {
    /// The bytes were read, hashed, and the hash written.
    Hashed,
    /// The row already had a hash by the time the UPDATE ran, so nothing
    /// was written. Not an error — this is the idempotency guard doing its
    /// job.
    AlreadyHashed,
    /// The object could not be read. The row is still NULL, which still
    /// means "fetch", which is still correct.
    Unreadable,
}

/// Rows still missing a hash, oldest first, starting strictly after
/// `after` (asset ids are UUIDv7, so id order is creation order).
///
/// The cursor is what keeps a permanently unreadable object from wedging
/// the loop: a failed row stays NULL but the cursor still advances past
/// it, so the next batch is genuinely new work rather than the same
/// failure forever.
pub async fn select_candidates(
    conn: &mut PgConnection,
    after: Option<Uuid>,
    limit: i64,
) -> Result<Vec<BackfillCandidate>, sqlx::Error> {
    // `after` is optional: a NULL cursor means "from the start".
    sqlx::query_as!(
        BackfillCandidate,
        "SELECT asset_id, storage_path FROM canvas_image_assets
         WHERE content_hash IS NULL AND ($1::uuid IS NULL OR asset_id > $1)
         ORDER BY asset_id ASC
         LIMIT $2",
        after,
        limit
    )
    .fetch_all(&mut *conn)
    .await
}

/// Read one asset's stored bytes, hash them, and record the digest.
///
/// This is the whole job, for one row. It is deliberately the only place
/// that writes a backfilled hash, so "we never wrote a hash we did not
/// compute from the bytes" is a claim about a single function.
pub async fn backfill_asset(
    pool: &PgPool,
    cfg: &RustFsConfig,
    candidate: &BackfillCandidate,
) -> BackfillOutcome {
    let bytes = match read_object(cfg, &candidate.storage_path).await {
        Ok(bytes) => bytes,
        Err(err) => {
            // Leaving the row NULL is the conservative choice: NULL costs a
            // refetch, a wrong hash costs the client the asset permanently.
            eprintln!(
                "[content-hash backfill] ⚠️  skipping asset {} ({}): {err}",
                candidate.asset_id, candidate.storage_path
            );
            return BackfillOutcome::Unreadable;
        }
    };

    // The same call the upload path makes over the same (stored, WebP)
    // bytes. Not a reimplementation — a reuse, because a second hasher
    // that drifted by one byte would be undetectable here and fatal at
    // the client.
    let hash = thunderforge_cache_core::Fingerprint::of_bytes(&bytes).to_hex();

    let asset_id = candidate.asset_id;
    // The idempotency guard: only ever fill a hole.
    let updated = sqlx::query!(
        "UPDATE canvas_image_assets SET content_hash = $2
         WHERE asset_id = $1 AND content_hash IS NULL",
        asset_id,
        hash
    )
    .execute(pool)
    .await;

    match updated {
        Ok(done) if done.rows_affected() == 1 => BackfillOutcome::Hashed,
        Ok(_) => BackfillOutcome::AlreadyHashed,
        Err(err) => {
            eprintln!("[content-hash backfill] ⚠️  failed to record hash for {asset_id}: {err}");
            BackfillOutcome::Unreadable
        }
    }
}

/// Spawn the paced backfill.
///
/// Runs until it has walked every row that was missing a hash at the time
/// it reached it, then exits — there is no steady-state work here, because
/// the upload path has always written a hash. Restarting the server
/// restarts the walk, which is also how objects that were unreadable once
/// get another chance.
/// Takes the whole state rather than a pool because the object store's
/// address is a resolved setting now. Resolved once per pass rather than once
/// per process, so a walk that is still running when an operator corrects an
/// endpoint picks up the correction on its next batch instead of spending the
/// rest of its life reading from the wrong place.
///
/// Spec 127 US6: a finite supervised job: contained, never restarted, and
/// once done never held against liveness.
pub fn spawn_content_hash_backfill_task(state: AppState) {
    crate::resilience::supervisor::Supervisor::global().spawn_finite(
        crate::resilience::supervisor::LoopName::ContentHashBackfill,
        async move {
        let pool = state.pg.clone();
        let cfg = RustFsConfig::resolve(&state).await;
        let mut cursor: Option<Uuid> = None;
        let mut hashed = 0usize;
        let mut skipped = 0usize;

        loop {
            let batch = {
                let found = match crate::db::acquire(&pool).await {
                    Ok(mut conn) => select_candidates(&mut conn, cursor, BATCH_SIZE)
                        .await
                        .map_err(|e| e.to_string()),
                    Err(e) => Err(e.to_string()),
                };
                match found {
                    Ok(batch) => batch,
                    Err(err) => {
                        eprintln!("[content-hash backfill] ⚠️  candidate query failed: {err}");
                        return;
                    }
                }
            };

            if batch.is_empty() {
                if hashed > 0 || skipped > 0 {
                    eprintln!(
                        "[content-hash backfill] ✅ done: {hashed} hashed, {skipped} left NULL (unreadable)"
                    );
                }
                return;
            }

            for candidate in batch {
                cursor = Some(candidate.asset_id);
                match backfill_asset(&pool, &cfg, &candidate).await {
                    BackfillOutcome::Hashed => hashed += 1,
                    BackfillOutcome::AlreadyHashed => {}
                    BackfillOutcome::Unreadable => skipped += 1,
                }
                tokio::time::sleep(PAUSE_BETWEEN_ASSETS).await;
            }

            tokio::time::sleep(PAUSE_BETWEEN_BATCHES).await;
        }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::mutations_assets::{GraphQLCanvasImageAssetKind, upload_canvas_image_impl};
    use crate::storage::rustfs::{object_key, write_object};
    use crate::test_support::pg::{
        insert_test_scene, insert_test_user, insert_test_world, test_db,
    };
    use crate::test_support::test_app_state;

    /// A minimal 1x1 PNG, same fixture the upload tests use.
    fn tiny_png_bytes() -> Vec<u8> {
        // 1x1 transparent PNG.
        base64_decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
        )
    }

    fn base64_decode(s: &str) -> Vec<u8> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        STANDARD.decode(s).expect("fixture must be valid base64")
    }

    /// Inserts a row with an explicit `content_hash`, mirroring the shape a
    /// pre-backfill row has (`None`) or a done one (`Some`).
    async fn insert_asset_row(
        conn: &mut PgConnection,
        owner_id: Uuid,
        world_id: Uuid,
        scene_id: Uuid,
        storage_path: String,
        content_hash: Option<String>,
    ) -> Uuid {
        let asset_id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO canvas_image_assets
                 (asset_id, world_id, scene_id, owner_user_id, storage_path, original_format,
                  width_px, height_px, byte_size, kind, created_by, updated_by, created_at,
                  updated_at, content_hash)
             VALUES ($1, $2, $3, $4, $5, 'png', 1, 1, 1, $6, $4, $4, $7, $7, $8)",
            asset_id,
            world_id,
            scene_id,
            owner_id,
            storage_path,
            crate::db_types::CanvasImageAssetKindEnum::Background
                as crate::db_types::CanvasImageAssetKindEnum,
            now,
            content_hash,
        )
        .execute(&mut *conn)
        .await
        .expect("failed to insert test asset row");
        asset_id
    }

    async fn stored_hash(conn: &mut PgConnection, asset_id: Uuid) -> Option<String> {
        sqlx::query_scalar!(
            "SELECT content_hash FROM canvas_image_assets WHERE asset_id = $1",
            asset_id
        )
        .fetch_one(&mut *conn)
        .await
        .expect("row should exist")
    }

    /// The job's whole purpose: a row left NULL by the map-import bug ends
    /// up holding the digest of the bytes that are really in storage — not
    /// of anything else, and not of nothing.
    #[tokio::test]
    async fn a_row_with_no_hash_gets_the_digest_of_its_actual_bytes() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();

        let asset_id = Uuid::now_v7();
        let key = object_key(owner_id, world_id, Some(scene_id), asset_id);
        let bytes = b"not really a webp, but these are the stored bytes".to_vec();
        let cfg = RustFsConfig::from_env();
        write_object(&cfg, &key, bytes.clone(), "image/webp")
            .await
            .expect("test object write should succeed");

        let row_id =
            insert_asset_row(&mut conn, owner_id, world_id, scene_id, key.clone(), None).await;
        drop(conn);

        let outcome = backfill_asset(
            &state.pg,
            &cfg,
            &BackfillCandidate {
                asset_id: row_id,
                storage_path: key,
            },
        )
        .await;
        assert_eq!(outcome, BackfillOutcome::Hashed);

        let mut conn = state.pg.acquire().await.unwrap();
        assert_eq!(
            stored_hash(&mut conn, row_id).await.as_deref(),
            Some(thunderforge_cache_core::Fingerprint::of_bytes(&bytes).to_hex()).as_deref(),
            "the backfilled value must be the digest of the bytes in storage"
        );
    }

    /// Re-running the job must never disturb a hash that is already there.
    /// The guard is what makes it safe to restart the server mid-run, and
    /// safe for two servers to run the job at once: the worst case is a
    /// wasted object read, never a clobbered digest.
    #[tokio::test]
    async fn a_row_that_already_has_a_hash_is_left_alone() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();

        let asset_id = Uuid::now_v7();
        let key = object_key(owner_id, world_id, Some(scene_id), asset_id);
        let cfg = RustFsConfig::from_env();
        write_object(
            &cfg,
            &key,
            b"different bytes entirely".to_vec(),
            "image/webp",
        )
        .await
        .expect("test object write should succeed");

        // A well-formed hash that deliberately does NOT match the object:
        // if the job overwrote existing values, this test would notice.
        let pre_existing = "a".repeat(64);
        let row_id = insert_asset_row(
            &mut conn,
            owner_id,
            world_id,
            scene_id,
            key.clone(),
            Some(pre_existing.clone()),
        )
        .await;
        drop(conn);

        let outcome = backfill_asset(
            &state.pg,
            &cfg,
            &BackfillCandidate {
                asset_id: row_id,
                storage_path: key,
            },
        )
        .await;
        assert_eq!(outcome, BackfillOutcome::AlreadyHashed);

        let mut conn = state.pg.acquire().await.unwrap();
        assert_eq!(
            stored_hash(&mut conn, row_id).await.as_deref(),
            Some(pre_existing.as_str()),
            "an existing hash must survive the job untouched"
        );
    }

    /// An object that is gone from storage must not poison the row and must
    /// not end the run. NULL costs one refetch; a guessed hash would cost
    /// the client that asset forever, and a panic would cost every later
    /// row its backfill.
    #[tokio::test]
    async fn an_unreadable_object_leaves_the_row_null_and_the_run_continues() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();
        let cfg = RustFsConfig::from_env();

        // Row 1: points at a key that was never written.
        let missing_key = object_key(owner_id, world_id, Some(scene_id), Uuid::now_v7());
        let missing_row = insert_asset_row(
            &mut conn,
            owner_id,
            world_id,
            scene_id,
            missing_key.clone(),
            None,
        )
        .await;

        // Row 2: a perfectly good asset that must still get hashed.
        let good_asset_id = Uuid::now_v7();
        let good_key = object_key(owner_id, world_id, Some(scene_id), good_asset_id);
        let good_bytes = b"readable stored bytes".to_vec();
        write_object(&cfg, &good_key, good_bytes.clone(), "image/webp")
            .await
            .expect("test object write should succeed");
        let good_row = insert_asset_row(
            &mut conn,
            owner_id,
            world_id,
            scene_id,
            good_key.clone(),
            None,
        )
        .await;
        drop(conn);

        let missing_outcome = backfill_asset(
            &state.pg,
            &cfg,
            &BackfillCandidate {
                asset_id: missing_row,
                storage_path: missing_key,
            },
        )
        .await;
        assert_eq!(missing_outcome, BackfillOutcome::Unreadable);

        let good_outcome = backfill_asset(
            &state.pg,
            &cfg,
            &BackfillCandidate {
                asset_id: good_row,
                storage_path: good_key,
            },
        )
        .await;
        assert_eq!(
            good_outcome,
            BackfillOutcome::Hashed,
            "one unreadable object must not stop the rows after it"
        );

        let mut conn = state.pg.acquire().await.unwrap();
        assert_eq!(
            stored_hash(&mut conn, missing_row).await,
            None,
            "an unreadable object must leave NULL — which still means 'fetch' — not a guess"
        );
        assert_eq!(
            stored_hash(&mut conn, good_row).await.as_deref(),
            Some(thunderforge_cache_core::Fingerprint::of_bytes(&good_bytes).to_hex()).as_deref()
        );
    }

    /// The property everything else rests on: the digest this job writes is
    /// byte-for-byte the digest the upload path would have written for the
    /// same asset. If these two ever disagreed, every backfilled asset would
    /// fail the client's integrity check and become permanently unfetchable
    /// — a failure that looks like a healthy database.
    ///
    /// Proven the only way that admits no drift: upload for real, remember
    /// the hash the upload path recorded, blank the column to recreate a
    /// pre-backfill row, run the job, and require the same value back.
    #[tokio::test]
    async fn the_backfilled_digest_equals_what_the_upload_path_would_have_written() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);

        let asset = upload_canvas_image_impl(
            &state,
            owner_id,
            world_id,
            scene_id,
            GraphQLCanvasImageAssetKind::Background,
            tiny_png_bytes(),
        )
        .await
        .expect("owner's upload should succeed");
        let upload_path_hash = asset
            .content_hash
            .clone()
            .expect("the upload path always records a hash");

        // Recreate the pre-backfill state this job exists for.
        sqlx::query!(
            "UPDATE canvas_image_assets SET content_hash = NULL WHERE asset_id = $1",
            asset.asset_id
        )
        .execute(&state.pg)
        .await
        .expect("blanking the hash should succeed");

        let outcome = backfill_asset(
            &state.pg,
            &RustFsConfig::from_env(),
            &BackfillCandidate {
                asset_id: asset.asset_id,
                storage_path: asset.storage_path.clone(),
            },
        )
        .await;
        assert_eq!(outcome, BackfillOutcome::Hashed);

        let mut conn = state.pg.acquire().await.unwrap();
        assert_eq!(
            stored_hash(&mut conn, asset.asset_id).await.as_deref(),
            Some(upload_path_hash.as_str()),
            "backfill and upload must agree, or backfilled assets are unfetchable forever"
        );
    }

    /// Candidate selection is the other half of "never overwrite": the job
    /// only ever looks at rows that are missing a hash, so a row with one is
    /// never even read from storage.
    #[tokio::test]
    async fn candidate_selection_sees_only_rows_missing_a_hash() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();

        let cursor = Uuid::now_v7();
        let without = insert_asset_row(
            &mut conn,
            owner_id,
            world_id,
            scene_id,
            object_key(owner_id, world_id, Some(scene_id), Uuid::now_v7()),
            None,
        )
        .await;
        let with = insert_asset_row(
            &mut conn,
            owner_id,
            world_id,
            scene_id,
            object_key(owner_id, world_id, Some(scene_id), Uuid::now_v7()),
            Some("b".repeat(64)),
        )
        .await;

        // Anchored after a cursor minted just before both rows, so this sees
        // exactly the rows this test created and nothing else in the database.
        let candidates = select_candidates(&mut conn, Some(cursor), 100)
            .await
            .expect("candidate query should run");
        let ids: Vec<Uuid> = candidates.iter().map(|c| c.asset_id).collect();
        assert!(ids.contains(&without), "a NULL-hash row is work to be done");
        assert!(
            !ids.contains(&with),
            "a row that already has a hash must never be re-read from storage"
        );

        let _ = state;
    }

    /// The cursor is what keeps a permanently unreadable object from wedging
    /// the loop: rows before it are never revisited within a run, even
    /// though a failed row is still NULL and would otherwise match forever.
    #[tokio::test]
    async fn the_cursor_advances_past_a_row_that_stayed_null() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let scene_id = insert_test_scene(&mut db, world_id, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();

        let start = Uuid::now_v7();
        let first = insert_asset_row(
            &mut conn,
            owner_id,
            world_id,
            scene_id,
            object_key(owner_id, world_id, Some(scene_id), Uuid::now_v7()),
            None,
        )
        .await;
        let second = insert_asset_row(
            &mut conn,
            owner_id,
            world_id,
            scene_id,
            object_key(owner_id, world_id, Some(scene_id), Uuid::now_v7()),
            None,
        )
        .await;

        // Both rows are ahead of `start` and still NULL, so both are work.
        // (Other tests share this database, so assert on membership rather
        // than on exact pages — the ordering claim is what matters.)
        let batch = select_candidates(&mut conn, Some(start), 1000)
            .await
            .expect("candidate query");
        let ids: Vec<Uuid> = batch.iter().map(|c| c.asset_id).collect();
        let first_at = ids
            .iter()
            .position(|id| *id == first)
            .expect("first is work");
        let second_at = ids
            .iter()
            .position(|id| *id == second)
            .expect("second is work");
        assert!(first_at < second_at, "oldest first");

        // Even with `first` still NULL — as it would be after an unreadable
        // object — a cursor past it never offers it again.
        let next = select_candidates(&mut conn, Some(first), 1000)
            .await
            .expect("candidate query");
        let next_ids: Vec<Uuid> = next.iter().map(|c| c.asset_id).collect();
        assert!(
            !next_ids.contains(&first),
            "a row the run already tried must not come back within that run"
        );
        assert!(next_ids.contains(&second), "the run keeps moving forward");

        let _ = state;
    }
}
