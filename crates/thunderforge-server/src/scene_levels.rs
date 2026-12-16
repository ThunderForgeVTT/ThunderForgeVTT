//! Authoring a scene's levels: the floors of one place.
//!
//! A scene owns an ordered set of levels and every placed thing stands on
//! exactly one. This module is the Game Master's half — making, renaming,
//! ordering and removing floors, and carrying tokens between them by hand.
//! Who may *read* a level is `auth::level_visibility`; how a token walks
//! between two is `level_travel`.
//!
//! # The entry level and the scene are one board
//!
//! Every scene has exactly one entry level, and its board — background, size,
//! ambient light — is the scene's own, kept equal by a database trigger with
//! the scene leading. So an edit to the entry level's board is written to the
//! scene row and arrives on the level by that trigger, and naming a different
//! level the entry copies *its* board onto the scene. Everything that predates
//! levels (map import, the scene list, the engine) keeps reading the scene and
//! keeps being right.
//!
//! # Refusals are sentences
//!
//! Each function here answers [`LevelError::Refused`] with words a Game
//! Master can act on. They are all Game-Master-only, so there is nothing to
//! hide from the caller about what exists.

use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::models::{SceneLevel, Token};
use crate::play_pause::gate::refuse_scene_if_paused_pg;
use crate::world_events::{
    EVENT_CODE_SCENE_LEVEL_CHANGED, record_world_event_pg, world_id_for_scene_pg,
};

/// How many levels one scene may have.
///
/// A scene is one place. A dozen floors is a tall tower; past that the thing
/// being built is several places, and several scenes say so better.
pub const MAX_LEVELS_PER_SCENE: i64 = 12;

/// The values a level's ambient light may take — the column's own check.
const AMBIENT_LEVELS: [&str; 3] = ["bright", "dim", "dark"];

#[derive(Debug)]
pub enum LevelError {
    /// The request was understood and is not allowed; the text says why.
    Refused(String),
    Database(sqlx::Error),
}

impl From<sqlx::Error> for LevelError {
    fn from(e: sqlx::Error) -> Self {
        LevelError::Database(e)
    }
}

fn refused<T>(why: &str) -> Result<T, LevelError> {
    Err(LevelError::Refused(why.to_string()))
}

/// What a new level starts with. Anything left out is taken from the scene,
/// so a new floor is the same size and as well lit as the one below it.
#[derive(Debug, Default, Clone)]
pub struct NewLevel {
    pub name: String,
    pub hidden: Option<bool>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub ambient_light: Option<String>,
    pub background_asset_id: Option<Uuid>,
}

/// What to change about a level. `None` leaves a thing as it is.
#[derive(Debug, Default, Clone)]
pub struct LevelChanges {
    pub name: Option<String>,
    pub hidden: Option<bool>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub ambient_light: Option<String>,
    pub background_asset_id: Option<Uuid>,
    /// Remove the background. Wins over `background_asset_id`.
    pub clear_background: bool,
    /// Make this the scene's entry level.
    pub make_entry: bool,
    /// Spec 088 FR-092: with a new `background_asset_id`, wall the image's
    /// edges, replacing the edge walls the old background had.
    pub wall_edges: bool,
}

fn checked_name(name: &str) -> Result<String, LevelError> {
    let name = name.trim();
    if name.is_empty() {
        return refused("A level needs a name");
    }
    if name.chars().count() > 80 {
        return refused("A level's name is at most 80 characters");
    }
    Ok(name.to_string())
}

fn checked_size(width: Option<i32>, height: Option<i32>) -> Result<(), LevelError> {
    if width.is_some_and(|w| w <= 0) || height.is_some_and(|h| h <= 0) {
        return refused("A level's width and height must be more than zero");
    }
    Ok(())
}

fn checked_light(light: Option<String>) -> Result<Option<String>, LevelError> {
    let Some(light) = light else { return Ok(None) };
    let light = light.trim().to_ascii_lowercase();
    if !AMBIENT_LEVELS.contains(&light.as_str()) {
        return refused("A level's light is bright, dim or dark");
    }
    Ok(Some(light))
}

/// A background has to be an image of the same world: an asset id is a bare
/// reference, and another world's art must not be reachable by naming it.
async fn checked_background(
    conn: &mut PgConnection,
    scene_id: Uuid,
    asset_id: Option<Uuid>,
) -> Result<(), LevelError> {
    let Some(asset_id) = asset_id else {
        return Ok(());
    };
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&mut *conn)
    .await?;
    let found = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM canvas_image_assets
           WHERE asset_id = $1 AND world_id = $2"#,
        asset_id,
        world_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    if found == 0 {
        return refused("That image is not in this world");
    }
    Ok(())
}

/// The gate every function here passes first: the caller runs the scene's
/// world, and the world is not paused.
async fn authorize(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
) -> Result<(), LevelError> {
    if !crate::world::twins::is_dm_of_scene(conn, user_id, is_admin, scene_id).await? {
        return refused("Only the Game Master may change a scene's levels");
    }
    refuse_scene_if_paused_pg(conn, scene_id)
        .await
        .map_err(sqlx::Error::from)?;
    Ok(())
}

async fn load_level(conn: &mut PgConnection, level_id: Uuid) -> Result<SceneLevel, LevelError> {
    match select_level(conn, level_id).await? {
        Some(level) => Ok(level),
        None => refused("Level not found"),
    }
}

async fn select_level(
    conn: &mut PgConnection,
    level_id: Uuid,
) -> Result<Option<SceneLevel>, sqlx::Error> {
    sqlx::query_as!(
        SceneLevel,
        "SELECT level_id, scene_id, name, sort_order, is_entry, hidden, background_image_path,
                background_asset_id, width, height, ambient_light, created_by, updated_by,
                created_at, updated_at
         FROM scene_levels WHERE level_id = $1 LIMIT 1",
        level_id
    )
    .fetch_optional(&mut *conn)
    .await
}

/// Tell the table a scene's levels changed. Names the level and nothing about
/// it: each client re-reads `sceneLevels`, and is answered for who it is.
async fn announce(
    conn: &mut PgConnection,
    scene_id: Uuid,
    action: &str,
    level_id: Option<Uuid>,
    user_id: Uuid,
) {
    crate::scene_fingerprint::refresh_scene_fingerprint_pg(conn, scene_id, user_id).await;
    if let Ok(world_id) = world_id_for_scene_pg(conn, scene_id).await {
        let _ = record_world_event_pg(
            conn,
            world_id,
            EVENT_CODE_SCENE_LEVEL_CHANGED,
            Some(serde_json::json!({
                "action": action,
                "scene_id": scene_id,
                "level_id": level_id,
            })),
            user_id,
        )
        .await;
    }
}

/// Add a level on top of the scene's others.
pub async fn create_level(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    new: NewLevel,
) -> Result<SceneLevel, LevelError> {
    authorize(conn, user_id, is_admin, scene_id).await?;
    let name = checked_name(&new.name)?;
    checked_size(new.width, new.height)?;
    let light = checked_light(new.ambient_light)?;
    checked_background(conn, scene_id, new.background_asset_id).await?;

    let mut tx = conn.begin().await?;
    // The scene row is locked so two creations cannot both count eleven.
    let scene = sqlx::query!(
        "SELECT width, height, ambient_light FROM scenes WHERE scene_id = $1 LIMIT 1 FOR UPDATE",
        scene_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let existing: Vec<i32> = sqlx::query_scalar!(
        "SELECT sort_order FROM scene_levels WHERE scene_id = $1",
        scene_id
    )
    .fetch_all(&mut *tx)
    .await?;
    if existing.len() as i64 >= MAX_LEVELS_PER_SCENE {
        return refused("A scene has at most 12 levels");
    }
    let top = existing.iter().max().map_or(0, |highest| highest + 1);

    let level = sqlx::query_as!(
        SceneLevel,
        "INSERT INTO scene_levels
             (scene_id, name, sort_order, is_entry, hidden, background_asset_id, width,
              height, ambient_light, created_by, updated_by)
         VALUES ($1, $2, $3, false, $4, $5, $6, $7, $8, $9, $9)
         RETURNING level_id, scene_id, name, sort_order, is_entry, hidden,
                   background_image_path, background_asset_id, width, height, ambient_light,
                   created_by, updated_by, created_at, updated_at",
        scene_id,
        name,
        top,
        new.hidden.unwrap_or(false),
        new.background_asset_id,
        new.width.unwrap_or(scene.width),
        new.height.unwrap_or(scene.height),
        light.unwrap_or(scene.ambient_light),
        user_id,
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    announce(conn, scene_id, "created", Some(level.level_id), user_id).await;
    Ok(level)
}

/// Change a level, and optionally make it the scene's entry.
pub async fn update_level(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    level_id: Uuid,
    changes: LevelChanges,
) -> Result<SceneLevel, LevelError> {
    let level = load_level(conn, level_id).await?;
    let scene_id = level.scene_id;
    authorize(conn, user_id, is_admin, scene_id).await?;

    let name = changes.name.as_deref().map(checked_name).transpose()?;
    checked_size(changes.width, changes.height)?;
    let light = checked_light(changes.ambient_light.clone())?;
    if !changes.clear_background {
        checked_background(conn, scene_id, changes.background_asset_id).await?;
    }

    let mut tx = conn.begin().await?;
    let now = chrono::Utc::now().naive_utc();

    // What is the level's alone, whichever level it is. A field left out
    // keeps what it holds.
    sqlx::query!(
        "UPDATE scene_levels
         SET name = COALESCE($2, name), hidden = COALESCE($3, hidden),
             updated_by = $4, updated_at = $5
         WHERE level_id = $1",
        level_id,
        name,
        changes.hidden,
        user_id,
        now,
    )
    .execute(&mut *tx)
    .await?;

    // The board. Written to the level here; an entry level's is then
    // carried to the scene below, which is where it is really kept.
    let (path, asset): (Option<String>, Option<Uuid>) = if changes.clear_background {
        (None, None)
    } else if let Some(asset) = changes.background_asset_id {
        // A stored asset replaces a legacy path rather than sitting
        // beside it, so there is one answer to "what is drawn here".
        (None, Some(asset))
    } else {
        (
            level.background_image_path.clone(),
            level.background_asset_id,
        )
    };
    let width = changes.width.unwrap_or(level.width);
    let height = changes.height.unwrap_or(level.height);
    let ambient = light.clone().unwrap_or_else(|| level.ambient_light.clone());
    sqlx::query!(
        "UPDATE scene_levels
         SET background_image_path = $2, background_asset_id = $3, width = $4, height = $5,
             ambient_light = $6
         WHERE level_id = $1",
        level_id,
        path,
        asset,
        width,
        height,
        ambient,
    )
    .execute(&mut *tx)
    .await?;

    // Spec 088 FR-092: only a new background moves the edge walls.
    if let (Some(asset), false, true) = (
        changes.background_asset_id,
        changes.clear_background,
        changes.wall_edges,
    ) {
        perimeter::replace_level_perimeter(
            &mut tx,
            user_id,
            scene_id,
            level_id,
            (level.width, level.height),
            level.background_asset_id,
            asset,
        )
        .await?;
    }

    if changes.make_entry && !level.is_entry {
        // One entry per scene is a unique index, so the old one steps
        // down before the new one steps up.
        sqlx::query!(
            "UPDATE scene_levels SET is_entry = false WHERE scene_id = $1 AND is_entry = true",
            scene_id
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE scene_levels SET is_entry = true WHERE level_id = $1",
            level_id
        )
        .execute(&mut *tx)
        .await?;
    }

    if level.is_entry || changes.make_entry {
        // The scene leads; its trigger writes the same values back onto
        // whichever level is now the entry.
        sqlx::query!(
            "UPDATE scenes
             SET background_image_path = $2, background_asset_id = $3, width = $4,
                 height = $5, ambient_light = $6
             WHERE scene_id = $1",
            scene_id,
            path,
            asset,
            width,
            height,
            ambient,
        )
        .execute(&mut *tx)
        .await?;
    }

    let updated = select_level(&mut tx, level_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    tx.commit().await?;

    announce(conn, scene_id, "updated", Some(level_id), user_id).await;
    Ok(updated)
}

/// Put a scene's levels in the order given, lowest first.
///
/// `ordered` must name every level of the scene exactly once: an order with a
/// floor missing is not an order, and guessing where the missing one goes
/// would be deciding it for the Game Master.
pub async fn reorder_levels(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    scene_id: Uuid,
    ordered: &[Uuid],
) -> Result<Vec<SceneLevel>, LevelError> {
    authorize(conn, user_id, is_admin, scene_id).await?;

    let mut tx = conn.begin().await?;
    let mut current: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT level_id FROM scene_levels WHERE scene_id = $1 FOR UPDATE",
        scene_id
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut named = ordered.to_vec();
    current.sort();
    named.sort();
    if current != named {
        return refused("Name every level of the scene once, in the order you want");
    }

    // The order is unique per scene but checked at commit, so the rows
    // may pass through each other's places on the way.
    for (position, level_id) in ordered.iter().enumerate() {
        sqlx::query!(
            "UPDATE scene_levels SET sort_order = $2, updated_by = $3 WHERE level_id = $1",
            level_id,
            position as i32,
            user_id,
        )
        .execute(&mut *tx)
        .await?;
    }

    let levels = sqlx::query_as!(
        SceneLevel,
        "SELECT level_id, scene_id, name, sort_order, is_entry, hidden, background_image_path,
                background_asset_id, width, height, ambient_light, created_by, updated_by,
                created_at, updated_at
         FROM scene_levels WHERE scene_id = $1 ORDER BY sort_order ASC",
        scene_id
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;

    announce(conn, scene_id, "reordered", None, user_id).await;
    Ok(levels)
}

/// Remove a level and everything built on it.
///
/// Refused for the scene's last level and for its entry level — a scene with
/// no way in is not a scene — and refused while any token stands there:
/// walls and lights are scenery and go with the floor, but a token is
/// somebody's character, and deleting a floor must never be how one is lost.
pub async fn delete_level(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    level_id: Uuid,
) -> Result<Uuid, LevelError> {
    let level = load_level(conn, level_id).await?;
    let scene_id = level.scene_id;
    authorize(conn, user_id, is_admin, scene_id).await?;

    let mut tx = conn.begin().await?;
    let count = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM scene_levels WHERE scene_id = $1"#,
        scene_id
    )
    .fetch_one(&mut *tx)
    .await?;
    if count <= 1 {
        return refused("A scene keeps at least one level");
    }
    let is_entry = sqlx::query_scalar!(
        "SELECT is_entry FROM scene_levels WHERE level_id = $1 LIMIT 1 FOR UPDATE",
        level_id
    )
    .fetch_one(&mut *tx)
    .await?;
    if is_entry {
        return refused(
            "This is the scene's entry level. Make another level the entry before deleting it",
        );
    }
    let standing = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM tokens WHERE level_id = $1"#,
        level_id
    )
    .fetch_one(&mut *tx)
    .await?;
    if standing > 0 {
        return refused("Move the tokens off this level before deleting it");
    }

    // Walls, lights, shapes, interactives and fog go by foreign key.
    sqlx::query!("DELETE FROM scene_levels WHERE level_id = $1", level_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    announce(conn, scene_id, "deleted", Some(level_id), user_id).await;
    Ok(level_id)
}

/// Carry tokens to a level by hand — the Game Master's lift.
///
/// Every token must already be in the level's scene; this moves between
/// floors, not between places. With a point given the tokens are set down
/// around it, fanned out so they do not stack; without one each keeps the
/// position it had, which is right for floors drawn one above the other.
/// The lights a token carries go with it.
pub async fn move_tokens_to_level(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    token_ids: &[Uuid],
    level_id: Uuid,
    at: Option<(f64, f64)>,
) -> Result<Vec<Token>, LevelError> {
    let level = load_level(conn, level_id).await?;
    let scene_id = level.scene_id;
    authorize(conn, user_id, is_admin, scene_id).await?;
    if token_ids.is_empty() {
        return Ok(Vec::new());
    }
    if at.is_some_and(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return refused("That is not a place on the level");
    }

    let mut tx = conn.begin().await?;
    let here: Vec<Uuid> = sqlx::query_scalar!(
        "SELECT token_id FROM tokens WHERE token_id = ANY($1) AND scene_id = $2 FOR UPDATE",
        token_ids,
        scene_id,
    )
    .fetch_all(&mut *tx)
    .await?;
    if token_ids.iter().any(|token_id| !here.contains(token_id)) {
        return refused("Every token must be in the same scene as the level");
    }

    let step: i32 = sqlx::query_scalar!(
        "SELECT grid_size FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&mut *tx)
    .await?;
    let mut taken: Vec<(f64, f64)> = sqlx::query!(
        "SELECT x, y FROM tokens WHERE level_id = $1 AND token_id <> ALL($2)",
        level_id,
        token_ids,
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|row| (row.x, row.y))
    .collect();

    let mut moved = Vec::with_capacity(token_ids.len());
    for token_id in token_ids {
        let token = match at {
            Some(centre) => {
                let (x, y) = crate::level_travel::free_spot(centre, f64::from(step.max(1)), &taken);
                taken.push((x, y));
                sqlx::query_as!(
                    Token,
                    "UPDATE tokens SET level_id = $2, x = $3, y = $4 WHERE token_id = $1
                     RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata,
                               created_at, updated_at, owner_user_id, is_primary, photo_url,
                               token_type, name_visible_to_players, linked, system_data,
                               level_id",
                    token_id,
                    level_id,
                    x,
                    y,
                )
                .fetch_one(&mut *tx)
                .await?
            }
            None => {
                sqlx::query_as!(
                    Token,
                    "UPDATE tokens SET level_id = $2 WHERE token_id = $1
                     RETURNING token_id, scene_id, actor_id, x, y, rotation, scale, metadata,
                               created_at, updated_at, owner_user_id, is_primary, photo_url,
                               token_type, name_visible_to_players, linked, system_data,
                               level_id",
                    token_id,
                    level_id,
                )
                .fetch_one(&mut *tx)
                .await?
            }
        };
        let lights = sqlx::query!(
            "UPDATE light_sources SET level_id = $2, x = $3, y = $4 WHERE attached_token_id = $1",
            token_id,
            level_id,
            token.x,
            token.y,
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();
        moved.push((token, lights > 0));
    }
    tx.commit().await?;

    let mut out = Vec::with_capacity(moved.len());
    for (token, lights_moved) in moved {
        crate::level_travel::announce(conn, &token, lights_moved, user_id).await;
        out.push(token);
    }
    Ok(out)
}

/// How many tokens stand on each level of a scene. A Game Master's view.
pub async fn token_counts(
    conn: &mut PgConnection,
    scene_id: Uuid,
) -> Result<std::collections::HashMap<Uuid, i64>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"SELECT level_id, count(*) AS "count!" FROM tokens
           WHERE scene_id = $1 GROUP BY level_id"#,
        scene_id
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.level_id, row.count))
    .collect())
}

#[path = "scene_levels_perimeter.rs"]
mod perimeter;

#[cfg(test)]
#[path = "scene_levels_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "scene_levels_perimeter_tests.rs"]
mod perimeter_tests;
