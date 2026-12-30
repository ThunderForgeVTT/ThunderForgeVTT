//! Spec 012: lore entry ownership/permission enforcement — generalizes
//! `auth::actor_permissions` (spec 010) to `world_lore_entries`: the
//! world's DM (Owner or GM role) always has implicit, un-removable
//! `Owner`-equivalent access to every lore entry in their world; every
//! other member defaults to `Viewer` unless an explicit
//! `world_lore_permissions` row says otherwise. See
//! `specs/012-lore-wiki/data-model.md` and `contracts/lore-crud.md`.

// Spec 027 (US5): the `effective_lore_permission` / `require_lore_permission` pair that
// lived here is now generated from the single declaration in
// `auth::permissioned_entities`, under the same names and signatures — so no
// caller changed. Three other modules carried a near-verbatim copy of the same
// logic; one of them shipped without its member-removal cleanup, which is the
// privilege leak that motivated consolidating them.
//
// Re-exported here so existing import paths keep working.
pub use crate::auth::permissioned_entities::{
    effective_lore_permission, effective_lore_permission_on, require_lore_permission,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::types::ActorPermissionLevel;
    use crate::test_support::pg::{
        insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
        test_db,
    };
    use crate::test_support::test_app_state;

    /// The world's DM always resolves to `Owner`, even with zero explicit
    /// permission rows.
    #[tokio::test]
    async fn dm_always_resolves_to_owner_with_no_explicit_rows() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let entry_id = insert_test_lore_entry(&mut conn, world_id, owner_id);

        let level = effective_lore_permission(&state, owner_id, false, entry_id)
            .await
            .expect("DM permission resolution should succeed");

        assert_eq!(level, ActorPermissionLevel::Owner);
    }

    /// FR-003: a member with no explicit `world_lore_permissions` row
    /// defaults to Viewer.
    #[tokio::test]
    async fn member_with_no_explicit_row_defaults_to_viewer() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let entry_id = insert_test_lore_entry(&mut conn, world_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let level = effective_lore_permission(&state, player_id, false, entry_id)
            .await
            .expect("permission resolution should succeed");

        assert_eq!(level, ActorPermissionLevel::Viewer);
    }

    /// `require_lore_permission` rejects a below-minimum caller and
    /// accepts an at-or-above one.
    #[tokio::test]
    async fn require_lore_permission_enforces_minimum() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let entry_id = insert_test_lore_entry(&mut conn, world_id, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");

        let denied = require_lore_permission(
            &state,
            player_id,
            false,
            entry_id,
            ActorPermissionLevel::Editor,
        )
        .await;
        assert!(
            denied.is_err(),
            "default-Viewer caller must not meet Editor minimum"
        );

        let allowed = require_lore_permission(
            &state,
            owner_id,
            false,
            entry_id,
            ActorPermissionLevel::Owner,
        )
        .await;
        assert!(
            allowed.is_ok(),
            "the DM (implicit Owner) must meet Owner minimum"
        );
    }
}
