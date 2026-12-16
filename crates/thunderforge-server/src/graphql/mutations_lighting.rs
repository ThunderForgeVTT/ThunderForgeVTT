//! GraphQL mutations for scene light sources (native canvas authoring).

use async_graphql::{Context, Error, Result as GraphQLResult};
use chrono::Utc;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::graphql::{
    GraphQLCreateLightSourceInput, GraphQLLightSource, GraphQLUpdateLightSourceInput, app_state,
    authenticated_user,
};
use crate::models::LightSource;
use crate::play_pause::gate::{refusal_or_pg, refuse_scene_if_paused_pg};
use crate::world::twins::is_dm_of_scene;
use crate::world_events::{
    EVENT_CODE_LIGHT_SOURCE_CHANGED, record_world_event_pg, world_id_for_scene_pg,
};

/// Record a light change, best-effort (`record_world_event_pg` logs failure).
async fn announce(
    conn: &mut PgConnection,
    action: &str,
    light_id: Uuid,
    scene_id: Uuid,
    user_id: Uuid,
) {
    if let Ok(world_id) = world_id_for_scene_pg(conn, scene_id).await {
        let _ = record_world_event_pg(
            conn,
            world_id,
            EVENT_CODE_LIGHT_SOURCE_CHANGED,
            Some(serde_json::json!({
                "action": action,
                "light_id": light_id,
                "scene_id": scene_id,
            })),
            user_id,
        )
        .await;
    }
}

/// A light's bright reach, checked against its dim reach (spec 045 FR-061).
///
/// Refused rather than clamped when a caller names both and they disagree: a
/// Game Master who typed a bright reach past the dim one has made a mistake
/// worth being told about, not one to be quietly corrected into a different
/// light.
fn checked_reaches(radius: f64, bright_radius: f64) -> Result<(), Error> {
    if !bright_radius.is_finite() || bright_radius < 0.0 {
        return Err(Error::new("A light's bright reach cannot be negative"));
    }
    if bright_radius > radius {
        return Err(Error::new(
            "A light's bright reach cannot be further than its dim reach",
        ));
    }
    Ok(())
}

/// Read the stored reaches and write the new ones in **one transaction**,
/// with the light's row locked while it happens.
///
/// The clamping rules need what is stored now — a dim reach pulled in brings
/// the bright one with it, and a bright reach is never stored past the dim —
/// so a read followed by an unguarded write clamps against a reach another
/// writer may already have moved. What the table then refuses is the honest
/// write: `light_sources_bright_within_dim` rejects the row, and a Game Master
/// who pushed the bright reach out while the dim one was shrinking is told
/// their change failed for no reason they can see.
///
/// The client queues its writes, but the server is what makes the rule true,
/// so it locks the row it is about to write, exactly as `combat::hit_points`
/// does. A second writer waits here and then reads what the first left.
async fn update_light_source_sync(
    conn: &mut PgConnection,
    light_id: uuid::Uuid,
    user_id: uuid::Uuid,
    is_admin: bool,
    mut update_data: crate::models::LightSourceUpdate,
) -> Result<LightSource, sqlx::Error> {
    let mut tx = conn.begin().await?;

    // The lock, and the read the clamp is decided from: one statement, so
    // nothing can change the reaches between them.
    let stored = sqlx::query!(
        "SELECT scene_id, radius, bright_radius FROM light_sources
         WHERE light_id = $1 LIMIT 1 FOR UPDATE",
        light_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    // 🔐 Authority to author content on a scene follows the world
    // role — the Owner and any GM, never a Player — not who happened
    // to create the scene. See `world_membership::is_dm_of_scene`.
    let Some(stored) = stored else {
        return Err(sqlx::Error::RowNotFound);
    };
    let (scene_id, stored_radius, stored_bright) =
        (stored.scene_id, stored.radius, stored.bright_radius);
    if !is_dm_of_scene(&mut tx, user_id, is_admin, scene_id).await? {
        return Err(sqlx::Error::RowNotFound);
    }
    refuse_scene_if_paused_pg(&mut tx, scene_id).await?;

    // Whichever reach was not named, the other is kept within:
    // a dim reach pulled in past the bright one brings the bright
    // one with it, and a bright reach is never stored past the dim.
    let radius = update_data.radius.unwrap_or(stored_radius);
    let bright = update_data.bright_radius.unwrap_or(stored_bright);
    if update_data.radius.is_some() || update_data.bright_radius.is_some() {
        update_data.bright_radius = Some(bright.clamp(0.0, radius.max(0.0)));
    }

    // A field left out keeps its value, as the Diesel changeset skipped `None`.
    let u = update_data;
    let light = sqlx::query_as!(
        LightSource,
        "UPDATE light_sources SET
             x = COALESCE($2, x),
             y = COALESCE($3, y),
             radius = COALESCE($4, radius),
             intensity = COALESCE($5, intensity),
             color = COALESCE($6, color),
             attached_token_id = COALESCE($7, attached_token_id),
             casts_shadows = COALESCE($8, casts_shadows),
             metadata = COALESCE($9, metadata),
             updated_by = $10,
             bright_radius = COALESCE($11, bright_radius)
         WHERE light_id = $1
         RETURNING light_id, scene_id, x, y, radius, intensity, color, attached_token_id,
                       casts_shadows, metadata, created_by, updated_by, created_at, updated_at,
                       bright_radius, level_id",
        light_id,
        u.x,
        u.y,
        u.radius,
        u.intensity,
        u.color,
        u.attached_token_id,
        u.casts_shadows,
        u.metadata,
        u.updated_by,
        u.bright_radius,
    )
    .fetch_one(&mut *tx)
    .await?;

    // In the transaction too: a client told the light changed must not be
    // able to read it before the change is there.
    announce(&mut tx, "updated", light_id, light.scene_id, user_id).await;

    tx.commit().await?;
    Ok(light)
}

#[derive(Default)]
pub struct LightSourceMutation;

#[async_graphql::Object]
impl LightSourceMutation {
    /// Create a new light source on a scene (scene owner only)
    async fn create_light_source(
        &self,
        ctx: &Context<'_>,
        input: GraphQLCreateLightSourceInput,
    ) -> GraphQLResult<GraphQLLightSource> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let now = Utc::now().naive_utc();

        let light_id = uuid::Uuid::now_v7();
        let scene_id = input.scene_id;
        let level_id = input.level_id;
        let x = input.x;
        let y = input.y;
        let radius = input.radius;
        // FR-062: a light created without a bright reach looks as every light
        // did before it had one.
        let bright_radius = input.bright_radius.unwrap_or(radius * 0.5);
        checked_reaches(radius, bright_radius)?;
        let intensity = input.intensity.unwrap_or(1.0);
        let color = input.color;
        let attached_token_id = input.attached_token_id;
        let casts_shadows = input.casts_shadows.unwrap_or(true);
        let metadata = input.metadata.map(|j| j.0);

        let inserted_light = async {
            let conn = &mut *conn;
            // 🔐 Authority to author content on a scene follows the world
            // role — the Owner and any GM, never a Player — not who happened
            // to create the scene. See `world_membership::is_dm_of_scene`.
            if !is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
                return Err(sqlx::Error::RowNotFound);
            }
            refuse_scene_if_paused_pg(conn, scene_id).await?;

            // A `NULL` level is left to the `fill_entry_level` trigger, which
            // puts the light on the scene's entry level.
            let light = sqlx::query_as!(
                LightSource,
                "INSERT INTO light_sources (light_id, scene_id, level_id, x, y, radius,
                     bright_radius, intensity, color, attached_token_id, casts_shadows,
                     metadata, created_by, updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13, $14, $14)
                 RETURNING light_id, scene_id, x, y, radius, intensity, color, attached_token_id,
                       casts_shadows, metadata, created_by, updated_by, created_at, updated_at,
                       bright_radius, level_id",
                light_id,
                scene_id,
                level_id,
                x,
                y,
                radius,
                bright_radius,
                intensity,
                color,
                attached_token_id,
                casts_shadows,
                metadata,
                user_id,
                now,
            )
            .fetch_one(&mut *conn)
            .await?;

            announce(conn, "created", light_id, scene_id, user_id).await;

            Ok::<_, sqlx::Error>(light)
        }
        .await
        .map_err(|e| {
            refusal_or_pg(
                e,
                "Failed to create light source (scene not found or not owned by you)",
            )
        })?;

        Ok(GraphQLLightSource::from(inserted_light))
    }

    /// Update an existing light source (scene owner only)
    async fn update_light_source(
        &self,
        ctx: &Context<'_>,
        light_id: uuid::Uuid,
        input: GraphQLUpdateLightSourceInput,
    ) -> GraphQLResult<GraphQLLightSource> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        if let (Some(radius), Some(bright_radius)) = (input.radius, input.bright_radius) {
            checked_reaches(radius, bright_radius)?;
        }
        let update_data = crate::models::LightSourceUpdate {
            bright_radius: input.bright_radius,
            x: input.x,
            y: input.y,
            radius: input.radius,
            intensity: input.intensity,
            color: input.color,
            attached_token_id: input.attached_token_id,
            casts_shadows: input.casts_shadows,
            metadata: input.metadata.map(|j| j.0),
            updated_by: user_id,
        };

        let updated_light =
            update_light_source_sync(&mut conn, light_id, user_id, is_admin, update_data)
                .await
                .map_err(|e| {
                    refusal_or_pg(
                        e,
                        "Failed to update light source (not found or not owned by you)",
                    )
                })?;

        Ok(GraphQLLightSource::from(updated_light))
    }

    /// Delete a light source (scene owner only)
    async fn delete_light_source(
        &self,
        ctx: &Context<'_>,
        light_id: uuid::Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;
        let is_admin = auth_user.is_admin;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let deleted = async {
            let conn = &mut *conn;
            // Look up the scene before deleting so we still have it for the NOTIFY payload.
            let scene_id = sqlx::query_scalar!(
                "SELECT scene_id FROM light_sources WHERE light_id = $1 LIMIT 1",
                light_id
            )
            .fetch_optional(&mut *conn)
            .await?;

            // 🔐 Authority to author content on a scene follows the world
            // role — the Owner and any GM, never a Player — not who happened
            // to create the scene. See `world_membership::is_dm_of_scene`.
            let authorized = match scene_id {
                Some(scene_id) => is_dm_of_scene(conn, user_id, is_admin, scene_id).await?,
                None => false,
            };
            if !authorized {
                // Nothing was deleted, which is what an unauthorized
                // caller has always been told — the refusal reads the
                // same as "no such light source" and leaks nothing either way.
                return Ok(0);
            }
            if let Some(scene_id) = scene_id {
                refuse_scene_if_paused_pg(conn, scene_id).await?;
            }

            let deleted_count =
                sqlx::query!("DELETE FROM light_sources WHERE light_id = $1", light_id)
                    .execute(&mut *conn)
                    .await?
                    .rows_affected();

            if deleted_count > 0
                && let Some(scene_id) = scene_id
            {
                announce(conn, "deleted", light_id, scene_id, user_id).await;
            }

            Ok::<_, sqlx::Error>(deleted_count)
        }
        .await
        .map_err(|e| refusal_or_pg(e, "Failed to delete light source"))?;

        Ok(deleted > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world, a scene and a light on it, at a dim reach of 100 and a bright
    /// reach of 50.
    async fn a_light(conn: &mut PgConnection, gm: uuid::Uuid) -> (uuid::Uuid, uuid::Uuid) {
        use crate::test_support::pg::{insert_test_scene, insert_test_world, test_db};

        let mut db = test_db();
        let world_id = insert_test_world(&mut db, gm);
        let scene_id = insert_test_scene(&mut db, world_id, gm);
        let light_id = uuid::Uuid::now_v7();
        let now = Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO light_sources (light_id, scene_id, x, y, radius, bright_radius,
                 intensity, casts_shadows, created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, 0.0, 0.0, 100.0, 50.0, 1.0, true, $3, $3, $4, $4)",
            light_id,
            scene_id,
            gm,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("insert light");
        (scene_id, light_id)
    }

    async fn reaches(conn: &mut PgConnection, light_id: uuid::Uuid) -> (f64, f64) {
        let row = sqlx::query!(
            "SELECT radius, bright_radius FROM light_sources WHERE light_id = $1 LIMIT 1",
            light_id
        )
        .fetch_one(&mut *conn)
        .await
        .expect("the light");
        (row.radius, row.bright_radius)
    }

    async fn write(
        conn: &mut PgConnection,
        light_id: uuid::Uuid,
        gm: uuid::Uuid,
        radius: Option<f64>,
        bright_radius: Option<f64>,
    ) -> Result<LightSource, sqlx::Error> {
        update_light_source_sync(
            conn,
            light_id,
            gm,
            false,
            crate::models::LightSourceUpdate {
                x: None,
                y: None,
                radius,
                intensity: None,
                color: None,
                attached_token_id: None,
                casts_shadows: None,
                metadata: None,
                updated_by: gm,
                bright_radius,
            },
        )
        .await
    }

    /// The reaches are read and written in one transaction, with the row
    /// locked — so two writers who arrive together cannot clamp against a
    /// reach the other has already moved.
    ///
    /// One shrinks the dim reach to 10, which pulls the bright reach in with
    /// it; the other pushes the bright reach out to 80, which is only ever
    /// stored within the dim one. Both orders end at the same place —
    /// `(10, 10)` — so the answer is the test's to assert rather than the
    /// scheduler's. Without the lock the second writer clamps 80 against the
    /// 100 the first has already replaced, and the table refuses the row it
    /// then tries to write (`light_sources_bright_within_dim`): the write is
    /// lost, and the caller is told nothing it can act on.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn two_writers_at_once_leave_one_light_and_lose_no_clamp() {
        // Needs two writers in flight at once, so it keeps a pool of its own size whatever
        // THUNDERFORGE_TEST_POOL_MAX says (spec 109 T043).
        let mut state = crate::test_support::test_app_state();
        state.pg = crate::test_support::test_pool_of(4);
        let gm = crate::test_support::pg::insert_test_user(&mut crate::test_support::pg::test_db());
        let light_id = {
            let mut conn = state.pg.acquire().await.expect("conn");
            a_light(&mut conn, gm).await.1
        };

        // Enough rounds that an unguarded read-then-write loses a clamp in
        // one of them; the lock makes every round the same.
        for round in 0..25 {
            {
                let mut conn = state.pg.acquire().await.expect("conn");
                write(&mut conn, light_id, gm, Some(100.0), Some(50.0))
                    .await
                    .expect("reset");
            }
            let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(2));
            let handles: Vec<_> = [(Some(10.0), None), (None, Some(80.0))]
                .into_iter()
                .map(|(radius, bright)| {
                    let pool = state.pg.clone();
                    let barrier = barrier.clone();
                    tokio::spawn(async move {
                        let mut conn = pool.acquire().await.expect("conn");
                        barrier.wait().await;
                        write(&mut conn, light_id, gm, radius, bright)
                            .await
                            .expect("written");
                    })
                })
                .collect();
            for handle in handles {
                handle.await.expect("task");
            }

            let mut conn = state.pg.acquire().await.expect("conn");
            assert_eq!(
                reaches(&mut conn, light_id).await,
                (10.0, 10.0),
                "round {round}: both writes landed, and the bright reach stayed within the dim one"
            );
        }
    }

    /// And the rules themselves, which the transaction must not have changed:
    /// a dim reach pulled in brings the bright one with it, and a bright reach
    /// named alone is stored within the dim reach that is already there.
    #[tokio::test]
    async fn shrinking_the_dim_reach_pulls_the_bright_one_in() {
        let state = crate::test_support::test_app_state();
        let mut conn = state.pg.acquire().await.expect("conn");
        let gm = crate::test_support::pg::insert_test_user(&mut crate::test_support::pg::test_db());
        let light_id = a_light(&mut conn, gm).await.1;

        write(&mut conn, light_id, gm, Some(20.0), None)
            .await
            .expect("dim in");
        assert_eq!(reaches(&mut conn, light_id).await, (20.0, 20.0));

        write(&mut conn, light_id, gm, None, Some(5.0))
            .await
            .expect("bright in");
        assert_eq!(reaches(&mut conn, light_id).await, (20.0, 5.0));

        write(&mut conn, light_id, gm, None, Some(500.0))
            .await
            .expect("bright out");
        assert_eq!(
            reaches(&mut conn, light_id).await,
            (20.0, 20.0),
            "a bright reach is never stored past the dim one"
        );
    }

    /// The rule every light-source mutation now asks, in the one place they all ask
    /// it: authority to author content on a scene is the caller's **world
    /// role** — Owner or GM — not who happened to create the scene.
    ///
    /// This replaces `light_source_mutations_are_scoped_to_scene_owner`, which asserted the old rule faithfully.
    /// That rule was the bug: two people both holding GM authority in one
    /// world, writing to one scene, had exactly half the writes refused,
    /// because whichever of them had not created the scene was refused every
    /// time. Both directions of that break are asserted below, along with the
    /// two answers that must stay refusals — a GM's new authority must not
    /// leak down to Players or out to non-members.
    #[tokio::test]
    async fn light_source_authority_follows_the_world_role_not_the_scene_creator() {
        use crate::test_support::pg::{
            insert_test_scene_named, insert_test_user, insert_test_world, insert_test_world_member,
            test_db,
        };

        let state = crate::test_support::test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        let gm_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, gm_id, "GM");
        let player_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, player_id, "Player");
        let stranger_id = insert_test_user(&mut db);

        // Two scenes in the same world, created by two different people.
        // Under the old rule each of them was an island.
        let owners_scene = insert_test_scene_named(&mut db, world_id, owner_id, "Owner's Scene");
        let gms_scene = insert_test_scene_named(&mut db, world_id, gm_id, "GM's Scene");

        let mut conn = state.pg.acquire().await.unwrap();
        assert!(
            is_dm_of_scene(&mut conn, gm_id, false, owners_scene)
                .await
                .unwrap(),
            "a member promoted to GM must be able to edit lights on a scene the Owner created"
        );
        assert!(
            is_dm_of_scene(&mut conn, owner_id, false, gms_scene)
                .await
                .unwrap(),
            "the world's Owner must be able to edit lights on a scene a GM created"
        );
        assert!(
            !is_dm_of_scene(&mut conn, player_id, false, owners_scene)
                .await
                .unwrap(),
            "a plain Player must not gain content authority from world membership"
        );
        assert!(
            !is_dm_of_scene(&mut conn, stranger_id, false, owners_scene)
                .await
                .unwrap(),
            "a non-member must not be able to edit lights in this world at all"
        );
    }
}
