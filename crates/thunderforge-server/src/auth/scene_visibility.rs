//! Who may see which scenes, and the canvas assets attached to them.
//!
//! Spec `028-client-world-cache` T045c. Scenes and canvas image assets carry
//! no permission-grant table of their own — the ADR-050 ladder covers actors,
//! items, abilities and lore — so the per-object visibility axis that applies
//! to them is `scenes.hidden`, the GM-only flag `scenes_impl` enforces.
//!
//! # The rule, stated once
//!
//! - A **DM** (world Owner or GM, or a site admin) sees every scene in the
//!   world, hidden or not.
//! - Anyone else sees scenes with `hidden = false`, **and the one scene the
//!   world is currently playing**, hidden or not.
//! - The `hidden` column defaults to **true**: a freshly created scene is
//!   invisible to players until the GM reveals it, or launches it.
//! - A **canvas asset** inherits the visibility of the scene it is attached
//!   to. `scene_id IS NULL` means it belongs to the world rather than to any
//!   scene, and is visible to every member.
//!
//! # Why the scene being played is not hidden from the people playing it
//!
//! `hidden` keeps a GM's unfinished prep out of the players' Scenes table.
//! Launching a scene is the opposite act — the GM deliberately putting it in
//! front of everyone — and a world's auto-created scene is hidden by default,
//! so without this carve-out the ordinary case was a player sitting at a
//! table whose map they were not allowed to know anything about. Concretely
//! it made `world_sync_plan` return an **empty plan** to every player in
//! every world whose scene had never been un-hidden: no scene state, no
//! assets, nothing cached, in a feature whose whole promise is that the
//! world's content is already on the device.
//!
//! It is one scene per world, chosen by the GM. Guessing another hidden
//! scene's id still answers `false`.
//!
//! # Why this module exists rather than the rule living at each call site
//!
//! It had two call sites answering differently. `world_sync_plan` narrowed a
//! world's assets to visible scenes, so a hidden scene's art never appeared
//! in a player's plan — while `GET /canvas-assets/{id}` authorized on world
//! membership alone, so the same player could fetch those exact bytes by
//! asking for the id directly. The plan was the only thing enforcing a rule
//! the bytes did not have.
//!
//! The two shapes below are deliberately different queries, not one function
//! used twice: a plan classifies every asset in a world and wants the visible
//! set in one round trip, while the byte route holds one asset and wants one
//! answer. Sharing a *predicate* across those would have cost the plan an
//! N+1. What they share is this module and the rule written above it.

use diesel::prelude::*;
use uuid::Uuid;

/// Every scene in `world_id` this caller may see.
///
/// `is_dm` is the caller's already-resolved DM-ness — Owner or GM in this
/// world, or a site admin. It is a parameter rather than something derived
/// here because both callers have just established it from
/// `require_world_member` and re-deriving it would take a second query to
/// answer a question already answered.
pub fn visible_scene_ids(
    conn: &mut PgConnection,
    is_dm: bool,
    world_id: Uuid,
) -> Result<Vec<Uuid>, diesel::result::Error> {
    let candidates = visible_before_moderation(conn, is_dm, world_id)?;
    let mut visible = Vec::with_capacity(candidates.len());
    for scene_id in candidates {
        // One indexed lookup per scene rather than a join: moderation's lazy
        // restoration writes as it reads, and only `effective_status_sync`
        // knows how. A world has tens of scenes, not thousands.
        if !scene_taken_down(conn, scene_id)? {
            visible.push(scene_id);
        }
    }
    Ok(visible)
}

/// Whether spec 015 has disabled this scene, asked fresh.
///
/// Never cached, for the reason `collections::resolve` gives: a cached answer
/// is wrong in both directions, and a counter-notice's restoration is
/// materialised only by being asked.
pub fn scene_taken_down(
    conn: &mut PgConnection,
    scene_id: Uuid,
) -> Result<bool, diesel::result::Error> {
    // Named through the enum a notice is filed under, so the string asked
    // about here is the one `submitTakedownNotice` writes.
    let entity = crate::graphql::types::ModerationEntityType::Scene.as_db_str();
    Ok(crate::moderation::effective_status_sync(conn, entity, scene_id)?.is_some())
}

fn visible_before_moderation(
    conn: &mut PgConnection,
    is_dm: bool,
    world_id: Uuid,
) -> Result<Vec<Uuid>, diesel::result::Error> {
    use crate::schema::scenes;

    if is_dm {
        return scenes::table
            .filter(scenes::world_id.eq(world_id))
            .select(scenes::scene_id)
            .load(conn);
    }

    // One extra read rather than a correlated subquery: this runs once per
    // plan, and the plan's cost is the asset classification below it, not
    // this.
    let active: Option<Uuid> = {
        use crate::schema::worlds;
        worlds::table
            .filter(worlds::id.eq(world_id))
            .select(worlds::active_scene_id)
            .first::<Option<Uuid>>(conn)
            .optional()?
            .flatten()
    };

    scenes::table
        .filter(scenes::world_id.eq(world_id))
        .filter(
            scenes::hidden
                .eq(false)
                .or(scenes::scene_id.nullable().eq(active)),
        )
        .select(scenes::scene_id)
        .load(conn)
}

/// Whether this caller may see the canvas asset attached to `scene_id`.
///
/// `None` — a world-scoped asset — is visible to any member, which is why
/// this takes the asset's scene rather than looking one up: the caller has
/// already loaded the asset row to find its world.
///
/// A scene id that matches no row answers `false`. That is the safe way to
/// be wrong about a dangling reference, and it costs nothing real: an asset
/// pointing at a deleted scene has no scene to be viewed from.
pub fn asset_scene_visible(
    conn: &mut PgConnection,
    is_dm: bool,
    scene_id: Option<Uuid>,
) -> Result<bool, diesel::result::Error> {
    use crate::schema::scenes;

    let Some(scene_id) = scene_id else {
        return Ok(true);
    };
    // Before the DM short-circuit, deliberately: a takedown binds the owner
    // too, and a DM who could still fetch the background by id would make the
    // scene's disappearance from their list cosmetic.
    if scene_taken_down(conn, scene_id)? {
        return Ok(false);
    }
    if is_dm {
        return Ok(true);
    }
    // The scene's own flag and its world's current scene, in one read: an
    // asset on the scene being played is reachable by the people playing it,
    // exactly as the scene itself is.
    use crate::schema::worlds;
    let row: Option<(bool, Option<Uuid>)> = scenes::table
        .inner_join(worlds::table.on(worlds::id.eq(scenes::world_id)))
        .filter(scenes::scene_id.eq(scene_id))
        .select((scenes::hidden, worlds::active_scene_id))
        .first::<(bool, Option<Uuid>)>(conn)
        .optional()?;

    // A scene id matching no row answers `false` — the safe way to be wrong
    // about a dangling reference.
    //
    // The decision itself is `thunderforge_authz`, where the eight-row truth
    // table lives; this function's job is to load the two facts it needs.
    Ok(match row {
        Some((hidden, active)) => thunderforge_authz::scene_visible(
            is_dm,
            thunderforge_authz::Scene {
                hidden,
                is_world_active_scene: active == Some(scene_id),
            },
        ),
        None => false,
    })
}

// ============================================================================
// Spec 109: the same three answers through sqlx. The Diesel forms above stay
// while their callers outside the identity area still hold a Diesel
// connection.
// ============================================================================

/// [`visible_scene_ids`] through sqlx (spec 109).
pub async fn visible_scene_ids_pg(
    conn: &mut sqlx::PgConnection,
    is_dm: bool,
    world_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let candidates = visible_before_moderation_pg(conn, is_dm, world_id).await?;
    let mut visible = Vec::with_capacity(candidates.len());
    for scene_id in candidates {
        // One indexed lookup per scene rather than a join, as above.
        if !scene_taken_down_pg(conn, scene_id).await? {
            visible.push(scene_id);
        }
    }
    Ok(visible)
}

/// [`scene_taken_down`] through sqlx (spec 109).
pub async fn scene_taken_down_pg(
    conn: &mut sqlx::PgConnection,
    scene_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let entity = crate::graphql::types::ModerationEntityType::Scene.as_db_str();
    Ok(effective_status_pg(conn, entity, scene_id).await?.is_some())
}

async fn visible_before_moderation_pg(
    conn: &mut sqlx::PgConnection,
    is_dm: bool,
    world_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    if is_dm {
        return sqlx::query_scalar!("SELECT scene_id FROM scenes WHERE world_id = $1", world_id)
            .fetch_all(&mut *conn)
            .await;
    }

    let active: Option<Uuid> = sqlx::query_scalar!(
        "SELECT active_scene_id FROM worlds WHERE id = $1 LIMIT 1",
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten();

    // `scene_id = NULL` is never true, so a world playing nothing reveals no
    // hidden scene: the same as Diesel's `nullable().eq(None)`.
    sqlx::query_scalar!(
        "SELECT scene_id FROM scenes WHERE world_id = $1 AND (hidden = false OR scene_id = $2)",
        world_id,
        active,
    )
    .fetch_all(&mut *conn)
    .await
}

/// [`asset_scene_visible`] through sqlx (spec 109).
pub async fn asset_scene_visible_pg(
    conn: &mut sqlx::PgConnection,
    is_dm: bool,
    scene_id: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let Some(scene_id) = scene_id else {
        return Ok(true);
    };
    // Before the DM short-circuit, deliberately, as above.
    if scene_taken_down_pg(conn, scene_id).await? {
        return Ok(false);
    }
    if is_dm {
        return Ok(true);
    }
    let row = sqlx::query!(
        "SELECT s.hidden, w.active_scene_id
         FROM scenes s INNER JOIN worlds w ON w.id = s.world_id
         WHERE s.scene_id = $1 LIMIT 1",
        scene_id,
    )
    .fetch_optional(&mut *conn)
    .await?;

    Ok(match row {
        Some(row) => thunderforge_authz::scene_visible(
            is_dm,
            thunderforge_authz::Scene {
                hidden: row.hidden,
                is_world_active_scene: row.active_scene_id == Some(scene_id),
            },
        ),
        None => false,
    })
}

// ----------------------------------------------------------------------------
// Spec 109: a private twin of `moderation::effective_status_sync`, which has no
// sqlx form yet (it belongs to the moderation area). The same rule, statement
// for statement, including the lazy restoration it writes and the adopter's
// notice that restoration sends (`moderation::reach::tell_of_restoration_sync`).
// Delete it for the moderation area's own twin once that exists.
// ----------------------------------------------------------------------------

async fn effective_status_pg(
    conn: &mut sqlx::PgConnection,
    entity_type: &str,
    entity_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    use crate::moderation::action_type;

    let Some(event) = sqlx::query!(
        "SELECT case_id, action_type, entity_type, entity_id, world_id, restoration_due_at
         FROM content_moderation_actions
         WHERE entity_type = $1 AND entity_id = $2
         ORDER BY created_at DESC
         LIMIT 1",
        entity_type,
        entity_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };

    // Lazy auto-restoration: a forwarded counter-notice whose waiting
    // period has elapsed, with no newer event recorded, restores now.
    if event.action_type == action_type::COUNTER_NOTICE_FORWARDED {
        if let Some(due_at) = event.restoration_due_at
            && chrono::Utc::now() >= due_at
        {
            sqlx::query!(
                "INSERT INTO content_moderation_actions
                     (case_id, action_type, entity_type, entity_id, world_id, account_id,
                      claimant_name, claimant_contact, copyrighted_work_description,
                      infringing_material_location, good_faith_statement, accuracy_statement,
                      signature, validity_result, missing_elements, counter_notice_id,
                      restoration_due_at, created_by)
                 VALUES ($1, $2, $3, $4, $5, NULL, '', '', '', '', false, false, '',
                         NULL, NULL, NULL, NULL, NULL)",
                event.case_id,
                action_type::CONTENT_RESTORED,
                event.entity_type,
                event.entity_id,
                event.world_id,
            )
            .execute(&mut *conn)
            .await?;
            tell_of_restoration_pg(conn, event.case_id, &event.entity_type, event.entity_id)
                .await?;

            return Ok(None);
        }
        // Waiting period not yet elapsed: content stays disabled while forwarded.
        return Ok(Some(action_type::CONTENT_DISABLED.to_string()));
    }

    let disabled = matches!(
        event.action_type.as_str(),
        action_type::CONTENT_DISABLED
            | action_type::CONTENT_REMAINS_DISABLED
            | action_type::CONTENT_DISABLED_AS_COPY
    );
    Ok(disabled.then_some(event.action_type))
}

/// `moderation::reach::tell_of_restoration_sync`, for [`effective_status_pg`].
async fn tell_of_restoration_pg(
    conn: &mut sqlx::PgConnection,
    case_id: Uuid,
    entity_type: &str,
    entity_id: Uuid,
) -> Result<(), sqlx::Error> {
    let is_child = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM content_moderation_actions
               WHERE case_id = $1 AND parent_case_id IS NOT NULL
           ) AS "is_child!""#,
        case_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    if !is_child {
        return Ok(());
    }
    let Some(adopter) = sqlx::query_scalar!(
        "SELECT adopted_by FROM content_adoptions
         WHERE copy_entity_type = $1 AND copy_entity_id = $2
         LIMIT 1",
        entity_type,
        entity_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(());
    };
    let name = match entity_type {
        "world_actor" => {
            sqlx::query_scalar!(
                "SELECT label FROM world_actors WHERE id = $1 LIMIT 1",
                entity_id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        "world_item" => {
            sqlx::query_scalar!(
                "SELECT name FROM world_items WHERE id = $1 LIMIT 1",
                entity_id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        "world_ability" => {
            sqlx::query_scalar!(
                "SELECT name FROM world_abilities WHERE id = $1 LIMIT 1",
                entity_id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        "world_lore_entry" => {
            sqlx::query_scalar!(
                "SELECT title FROM world_lore_entries WHERE id = $1 LIMIT 1",
                entity_id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        "scene" => {
            sqlx::query_scalar!(
                "SELECT name FROM scenes WHERE scene_id = $1 LIMIT 1",
                entity_id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        _ => None,
    };
    let Some(name) = name else {
        return Ok(());
    };
    crate::notices::record(
        conn,
        adopter,
        crate::notices::kind::ADOPTED_COPY_RESTORED,
        Some(serde_json::json!({ "caseIds": [case_id] })),
        Some(serde_json::json!({ "copies": [name] })),
    )
    .await
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
    use crate::test_support::test_app_state;

    /// A hidden scene, optionally the world's active one.
    async fn insert_hidden_scene(
        conn: &mut sqlx::PgConnection,
        world_id: Uuid,
        owner_id: Uuid,
        name: &str,
    ) -> Uuid {
        let scene_id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO scenes (scene_id, world_id, name, type, grid_size, grid_type, width,
                                 height, owner_id, hidden)
             VALUES ($1, $2, $3, 'battlemap', 5, 'square', 100, 100, $4, true)",
            scene_id,
            world_id,
            name,
            owner_id,
        )
        .execute(conn)
        .await
        .expect("failed to insert scene");
        scene_id
    }

    async fn launch(conn: &mut sqlx::PgConnection, world_id: Uuid, scene_id: Uuid) {
        sqlx::query!(
            "UPDATE worlds SET active_scene_id = $2 WHERE id = $1",
            world_id,
            scene_id,
        )
        .execute(conn)
        .await
        .expect("failed to set the active scene");
    }

    /// The carve-out and its edge, in one test.
    ///
    /// Two hidden scenes, one of them launched. A player must see the one
    /// they are playing — without it `world_sync_plan` hands them an empty
    /// plan and they cache nothing at all — and must still not see the
    /// other, or "the scene being played is visible" has quietly become
    /// "hidden means nothing". Asserting only the first half would pass on a
    /// change that dropped the filter entirely.
    #[tokio::test]
    async fn a_player_sees_the_scene_being_played_and_no_other_hidden_one() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();

        let played = insert_hidden_scene(&mut conn, world_id, owner_id, "Played").await;
        let prep = insert_hidden_scene(&mut conn, world_id, owner_id, "Unfinished Prep").await;
        launch(&mut conn, world_id, played).await;

        let visible = visible_scene_ids_pg(&mut conn, false, world_id)
            .await
            .expect("query");
        assert!(
            visible.contains(&played),
            "a player must see the scene their world is playing",
        );
        assert!(
            !visible.contains(&prep),
            "every other hidden scene must stay hidden from a player",
        );

        // And the DM still sees both, which is the rule the carve-out must
        // not have disturbed.
        let dm_visible = visible_scene_ids_pg(&mut conn, true, world_id)
            .await
            .expect("query");
        assert!(dm_visible.contains(&played) && dm_visible.contains(&prep));
    }

    /// Nothing is launched, so nothing hidden is visible. Guards against a
    /// `NULL` active scene matching a `NULL`-ish comparison and revealing
    /// every hidden scene at once.
    #[tokio::test]
    async fn a_world_playing_nothing_reveals_no_hidden_scene() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();
        let prep = insert_hidden_scene(&mut conn, world_id, owner_id, "Prep").await;

        let visible = visible_scene_ids_pg(&mut conn, false, world_id)
            .await
            .expect("query");
        assert!(
            !visible.contains(&prep),
            "with no active scene, a hidden scene stays hidden",
        );
    }

    /// The asset side of the same rule. The byte route asks this, so a
    /// player whose plan now lists the played scene's art must also be
    /// allowed to fetch the bytes — the two answering differently is the
    /// exact split this module was written to end.
    #[tokio::test]
    async fn art_on_the_scene_being_played_is_fetchable_and_other_hidden_art_is_not() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let mut conn = state.pg.acquire().await.unwrap();

        let played = insert_hidden_scene(&mut conn, world_id, owner_id, "Played").await;
        let prep = insert_hidden_scene(&mut conn, world_id, owner_id, "Prep").await;
        launch(&mut conn, world_id, played).await;

        assert!(
            asset_scene_visible_pg(&mut conn, false, Some(played))
                .await
                .expect("query")
        );
        assert!(
            !asset_scene_visible_pg(&mut conn, false, Some(prep))
                .await
                .expect("query")
        );
        // A world-scoped asset belongs to no scene and is every member's.
        assert!(
            asset_scene_visible_pg(&mut conn, false, None)
                .await
                .expect("query")
        );
    }
}
