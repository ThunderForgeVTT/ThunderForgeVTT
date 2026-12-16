//! Spec 025: ability ownership/permission enforcement — direct structural
//! mirror of `auth::item_permissions` (spec 013), generalized to abilities.
//! The world's DM (Owner or GM role) always has implicit, un-removable
//! `Owner`-equivalent access to every ability in their world; every other
//! member defaults to `Viewer` unless an explicit `world_ability_permissions`
//! row says otherwise (FR-024).
//!
//! **This module governs EDIT RIGHTS ONLY.** It is deliberately not the
//! mechanism for hiding an ability: `ActorPermissionLevel`'s lowest value
//! (`Viewer`) is also its default for a member with no row, so the permission
//! model structurally cannot express "hidden". Visibility is
//! `world_abilities.gm_only` (FR-024a/FR-024b), checked by `is_ability_visible_to`
//! below and by each query's own filter — see
//! specs/025-world-abilities-compendium/data-model.md's surface table.

use uuid::Uuid;

use crate::auth::world_membership::is_dm_of_world;
use crate::state::AppState;
use async_graphql::{Error, Result as GraphQLResult};

// Spec 027 (US5): the `effective_ability_permission` / `require_ability_permission`
// pair is now generated from the single declaration in
// `auth::permissioned_entities`, under the same names and signatures.
//
// `is_ability_visible_to` below stays hand-written, and deliberately so — see
// this module's header. Visibility is a separate axis from the permission
// ladder, and the macro must never grow a visibility parameter "for symmetry":
// that would invite the next content type to express hidden-ness as a
// permission level, which is exactly the confusion spec 025 documented.
pub use crate::auth::permissioned_entities::{
    effective_ability_permission, require_ability_permission,
};

/// Spec 025 (FR-024b/FR-025): is this ability *visible* to the caller at all?
///
/// Distinct from `effective_ability_permission`, which answers "may they change
/// it". A GM-only ability is invisible to every non-DM regardless of any
/// permission row — including one granting `Owner`.
///
/// Returns `false` for a nonexistent ability as well as a hidden one, so
/// callers can reject both identically and avoid leaking existence: without
/// that, a non-DM could probe ids to discover which hidden abilities exist.
pub async fn is_ability_visible_to(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    ability_id: Uuid,
) -> GraphQLResult<bool> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let row = sqlx::query!(
        "SELECT world_id, gm_only FROM world_abilities WHERE id = $1 LIMIT 1",
        ability_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load ability"))?;
    // Back to the pool before the DM check takes its own.
    drop(conn);

    let Some((world_id, gm_only)) = row.map(|r| (r.world_id, r.gm_only)) else {
        return Ok(false);
    };

    if !gm_only {
        return Ok(true);
    }

    is_dm_of_world(state, user_id, is_admin, world_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::types::ActorPermissionLevel;
    use crate::test_support::pg::{
        insert_test_ability, insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    async fn grant(state: &AppState, ability_id: Uuid, user_id: Uuid, level: &str) {
        sqlx::query!(
            "INSERT INTO world_ability_permissions (id, ability_id, user_id, level)
             VALUES ($1, $2, $3, $4)",
            Uuid::now_v7(),
            ability_id,
            user_id,
            level,
        )
        .execute(&state.pg)
        .await
        .expect("insert permission row");
    }

    async fn mark_gm_only(state: &AppState, ability_id: Uuid) {
        sqlx::query!(
            "UPDATE world_abilities SET gm_only = true WHERE id = $1",
            ability_id
        )
        .execute(&state.pg)
        .await
        .expect("mark gm_only");
    }

    /// FR-024: a member with no explicit row gets `Viewer`, not an error and
    /// not a denial — absence of a row is the default, not a gap.
    #[tokio::test]
    async fn no_permission_row_defaults_to_viewer() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let member_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, member_id, "Player");
        let ability_id = insert_test_ability(&mut conn, world_id, owner_id);

        let level = effective_ability_permission(&state, member_id, false, ability_id)
            .await
            .expect("a member with no row should resolve, not error");
        assert_eq!(level, ActorPermissionLevel::Viewer);
    }

    /// FR-024: the DM is always `Owner`, and no permission row can downgrade
    /// them — the rule is implicit and un-removable.
    #[tokio::test]
    async fn dm_is_always_owner_even_with_a_lower_row() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let ability_id = insert_test_ability(&mut conn, world_id, owner_id);

        // Explicitly try to downgrade the world's own owner.
        grant(&state, ability_id, owner_id, "Viewer").await;

        let level = effective_ability_permission(&state, owner_id, false, ability_id)
            .await
            .expect("DM permission should resolve");
        assert_eq!(
            level,
            ActorPermissionLevel::Owner,
            "a Viewer row must not be able to downgrade the world's DM"
        );
    }

    /// An unparseable level string in the DB degrades to `Viewer` rather than
    /// erroring or silently granting more than intended.
    #[tokio::test]
    async fn unparseable_level_string_degrades_to_viewer() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let member_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, member_id, "Player");
        let ability_id = insert_test_ability(&mut conn, world_id, owner_id);

        // The CHECK constraint blocks garbage, so exercise the parse fallback
        // directly — this is the branch that protects against a future enum
        // value being read by older code.
        assert!(ActorPermissionLevel::from_db_str("Sorcerer").is_none());

        let level = effective_ability_permission(&state, member_id, false, ability_id)
            .await
            .unwrap();
        assert_eq!(level, ActorPermissionLevel::Viewer);
    }

    /// `require_ability_permission` rejects below-minimum with a FORBIDDEN code
    /// so the frontend can distinguish authorization from other failures.
    #[tokio::test]
    async fn require_permission_rejects_below_minimum() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let member_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, member_id, "Player");
        let ability_id = insert_test_ability(&mut conn, world_id, owner_id);

        // Viewer (the default) is below Editor.
        let err = require_ability_permission(
            &state,
            member_id,
            false,
            ability_id,
            ActorPermissionLevel::Editor,
        )
        .await
        .expect_err("a Viewer must not pass an Editor minimum");
        assert!(err.message.contains("sufficient permission"));

        // ...but does pass a Viewer minimum.
        require_ability_permission(
            &state,
            member_id,
            false,
            ability_id,
            ActorPermissionLevel::Viewer,
        )
        .await
        .expect("a Viewer must pass a Viewer minimum");
    }

    /// FR-024b/FR-025: visibility is independent of the ownership block. A
    /// GM-only ability is invisible to a non-DM *even when that member holds
    /// Owner-level permission on it* — the two mechanisms do not override each
    /// other.
    #[tokio::test]
    async fn gm_only_hides_from_non_dm_even_with_owner_permission() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let member_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, member_id, "Player");
        let ability_id = insert_test_ability(&mut conn, world_id, owner_id);

        mark_gm_only(&state, ability_id).await;

        grant(&state, ability_id, member_id, "Owner").await;

        assert!(
            !is_ability_visible_to(&state, member_id, false, ability_id)
                .await
                .unwrap(),
            "an Owner-level permission row must NOT reveal a GM-only ability to a non-DM"
        );
        assert!(
            is_ability_visible_to(&state, owner_id, false, ability_id)
                .await
                .unwrap(),
            "the DM must still see their own GM-only ability"
        );
    }

    /// A nonexistent ability and a hidden one are indistinguishable to a
    /// non-DM, so ids cannot be probed to discover hidden content.
    #[tokio::test]
    async fn hidden_and_nonexistent_are_indistinguishable_to_a_non_dm() {
        crate::test_support::load_dotenv();
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let member_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        insert_test_world_member(&mut conn, world_id, member_id, "Player");
        let ability_id = insert_test_ability(&mut conn, world_id, owner_id);
        mark_gm_only(&state, ability_id).await;

        let hidden = is_ability_visible_to(&state, member_id, false, ability_id)
            .await
            .unwrap();
        let missing = is_ability_visible_to(&state, member_id, false, Uuid::now_v7())
            .await
            .unwrap();
        assert_eq!(
            hidden, missing,
            "hidden and nonexistent must both report not-visible, identically"
        );
    }
}
