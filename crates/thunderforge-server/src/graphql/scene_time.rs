//! `setSceneTimeOfDay`: the Game Master sets the table's time (spec 099 US5).
//!
//! The scene stores the hour its clock shows. Every client showing the scene
//! hands it to its engine's clock (`set_time_of_day`), which eases the dark,
//! the night map and the night lights to it over `overSecs`. The update and
//! its announcement are one transaction, as the scene's light is.

use async_graphql::{Context, Error, Object, Result as GraphQLResult};
use uuid::Uuid;

use crate::graphql::types_scene::GraphQLScene;
use crate::graphql::{app_state, authenticated_user};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

/// The longest a Game Master may pass time over, in seconds: a scene's
/// evening, not a session's.
pub const MAX_OVER_SECS: f64 = 600.0;

/// Testable core of `setSceneTimeOfDay`. `hour` is 0 to 24 (24 is midnight,
/// stored as 0), or `None` to stop the clock; `over_secs` passes the time
/// over that many seconds rather than at once.
pub async fn set_scene_time_of_day_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    hour: Option<f64>,
    over_secs: Option<f64>,
) -> GraphQLResult<GraphQLScene> {
    use sqlx::Connection as _;

    if hour.is_some_and(|h| !(0.0..=24.0).contains(&h)) {
        return Err(Error::new("An hour is from 0 to 24"));
    }
    if over_secs.is_some_and(|s| !(0.0..=MAX_OVER_SECS).contains(&s)) {
        return Err(Error::new("Time passes over 0 to 600 seconds"));
    }
    let hour = hour.map(|h| (h % 24.0) as f32);

    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|_| Error::new("Scene not found"))?;

    if !crate::auth::world_membership::is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the DM (Owner or GM) may change a scene's time",
        ));
    }

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let updated = async {
        let mut tx = conn.begin().await?;
        let scene = sqlx::query_as!(
            crate::models::Scene,
            r#"UPDATE scenes SET time_of_day = $1 WHERE scene_id = $2
               RETURNING scene_id, world_id, name, description, type AS type_, grid_size,
                         grid_type, width, height, metadata, owner_id, created_at, updated_at,
                         background_image_path, background_asset_id, summary_markdown,
                         summary_rendered_html, hidden, preview_asset_id, ambient_light,
                         time_of_day"#,
            hour,
            scene_id,
        )
        .fetch_one(&mut *tx)
        .await?;
        crate::world_events::record_world_event_pg(
            &mut tx,
            world_id,
            crate::world_events::EVENT_CODE_SCENE_TIME_CHANGED,
            Some(serde_json::json!({
                "sceneId": scene_id.to_string(),
                "hour": hour,
                "overSecs": over_secs,
            })),
            user_id,
        )
        .await
        .map_err(|e| sqlx::Error::Protocol(e.message))?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(scene)
    }
    .await
    .map_err(|_| Error::new("Failed to change the scene's time"))?;

    Ok(GraphQLScene::from(updated))
}

#[derive(Default)]
pub struct SceneTimeMutation;

#[Object]
impl SceneTimeMutation {
    /// Spec 099 US5: set the hour a scene's clock shows, at once or over
    /// `overSecs`; `null` stops the clock. Game Masters only.
    async fn set_scene_time_of_day(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
        hour: Option<f64>,
        over_secs: Option<f64>,
    ) -> GraphQLResult<GraphQLScene> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_scene_time_of_day_impl(
            state,
            user.user_id,
            user.is_admin,
            scene_id,
            hour,
            over_secs,
        )
        .await
    }
}

#[cfg(test)]
#[path = "scene_time_tests.rs"]
mod tests;
