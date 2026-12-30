//! Spec 010: actor ownership/permission enforcement.
//!
//! Replaces `world_actors.owned_by` (a single, non-null `Uuid`) as the
//! authorization source for actor edits and live-play token control with
//! a real, multi-entry permission model (`world_actor_permissions`):
//! the world's DM (Owner or GM role) always has implicit, un-removable
//! `Owner`-equivalent access to every actor in their world; every other
//! member defaults to `Viewer` unless an explicit row says otherwise.
//! See `specs/010-world-staging-actors/research.md` §3/§4.

// Spec 027 (US5): the `effective_actor_permission` / `require_actor_permission` pair that
// lived here is now generated from the single declaration in
// `auth::permissioned_entities`, under the same names and signatures — so no
// caller changed. Three other modules carried a near-verbatim copy of the same
// logic; one of them shipped without its member-removal cleanup, which is the
// privilege leak that motivated consolidating them.
//
// Re-exported here so existing import paths keep working.
pub use crate::auth::permissioned_entities::{
    effective_actor_permission, effective_actor_permission_on, require_actor_permission,
};

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    use crate::graphql::types::ActorPermissionLevel;
    use crate::test_support::pg::{
        insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
        insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    /// Spec 010: the world's DM (Owner via `worlds.created_by` fallback)
    /// always resolves to `Owner`, even with zero explicit permission rows.
    #[tokio::test]
    async fn dm_always_resolves_to_owner_with_no_explicit_rows() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = insert_test_actor(&mut conn, world_id, scene_id, owner_id);

        let level = effective_actor_permission(&state, owner_id, false, actor_id)
            .await
            .expect("DM permission resolution should succeed");

        assert_eq!(level, ActorPermissionLevel::Owner);
    }

    /// FR-016: a member with no explicit `world_actor_permissions` row
    /// defaults to Viewer.
    #[tokio::test]
    async fn member_with_no_explicit_row_defaults_to_viewer() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = insert_test_actor(&mut conn, world_id, scene_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let level = effective_actor_permission(&state, player_id, false, actor_id)
            .await
            .expect("permission resolution should succeed");

        assert_eq!(level, ActorPermissionLevel::Viewer);
    }

    /// Clarification: Owner is uncapped — multiple simultaneous
    /// Owner-level members are all accepted by `require_actor_permission`.
    #[tokio::test]
    async fn multiple_simultaneous_owners_are_all_accepted() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let scene_id = insert_test_scene(&mut conn, world_id, owner_id);
        let actor_id = insert_test_actor(&mut conn, world_id, scene_id, owner_id);

        let player_a = insert_test_user(&mut conn);
        let player_b = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_a, "Player");
        insert_test_world_member(&mut conn, world_id, player_b, "Player");

        let now = chrono::Utc::now().naive_utc();
        let mut pg = state.pg.acquire().await.unwrap();
        for user_id in [player_a, player_b] {
            sqlx::query!(
                "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, created_at, updated_at)
                 VALUES ($1, $2, $3, 'Owner', $4, $4)",
                Uuid::now_v7(),
                actor_id,
                user_id,
                now,
            )
            .execute(&mut *pg)
            .await
            .expect("failed to insert permission row");
        }
        drop(pg);

        for user_id in [player_a, player_b] {
            require_actor_permission(
                &state,
                user_id,
                false,
                actor_id,
                ActorPermissionLevel::Owner,
            )
            .await
            .expect("both simultaneous Owners should be accepted");
        }
    }
}
