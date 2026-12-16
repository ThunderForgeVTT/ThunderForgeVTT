//! User queries for profile, worlds, tokens, policies, and data exports.

use async_graphql::Context;

use crate::graphql::*;
use crate::mcp::directive::mcp;
use crate::state::AppState;
use crate::users::export_user_data_payload;

/// Testable core of `UserQuery::me` (see `actor.rs`'s `_impl` convention).
pub async fn me_impl(
    state: &AppState,
    user_id: uuid::Uuid,
) -> GraphQLResult<Option<crate::models::User>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    sqlx::query_as!(
        crate::models::User,
        "SELECT id, username, email, is_admin, password_hash, created_at, updated_at,
                two_factor_enabled, two_factor_secret_encrypted, two_factor_confirmed_at,
                two_factor_admin_required
         FROM users WHERE id = $1",
        user_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load user"))
}

/// Every world `created_by` this user.
async fn worlds_created_by(
    conn: &mut sqlx::PgConnection,
    user_id: uuid::Uuid,
) -> Result<Vec<crate::models::World>, sqlx::Error> {
    sqlx::query_as!(
        crate::models::World,
        "SELECT id, name, description, game_system_id, interface_pack_id, created_by,
                updated_by, created_at, updated_at, session_notes,
                allow_player_created_actors, genie_resource_carryover_enabled,
                default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                allow_player_actor_art, rolls_cleared_at, players_recap,
                players_recap_updated_at, link_previews
         FROM worlds WHERE created_by = $1",
        user_id,
    )
    .fetch_all(conn)
    .await
}

/// The worlds with these ids.
async fn worlds_with_ids(
    conn: &mut sqlx::PgConnection,
    ids: &[uuid::Uuid],
) -> Result<Vec<crate::models::World>, sqlx::Error> {
    sqlx::query_as!(
        crate::models::World,
        "SELECT id, name, description, game_system_id, interface_pack_id, created_by,
                updated_by, created_at, updated_at, session_notes,
                allow_player_created_actors, genie_resource_carryover_enabled,
                default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                allow_player_actor_art, rolls_cleared_at, players_recap,
                players_recap_updated_at, link_previews
         FROM worlds WHERE id = ANY($1)",
        ids,
    )
    .fetch_all(conn)
    .await
}

/// Testable core of `UserQuery::my_worlds_with_role` — every world the
/// caller owns or holds an accepted `world_members` row for, paired with
/// their role in it. Owned worlds win the role label ("Owner") over a
/// stray `world_members` row for the same world, since `created_by` is
/// this codebase's actual ownership source of truth (see
/// `auth/world_membership.rs`'s `require_world_member` for the same
/// created_by-then-world_members fallback pattern).
pub async fn my_worlds_with_role_impl(
    state: &AppState,
    user_id: uuid::Uuid,
) -> GraphQLResult<Vec<(crate::models::World, String)>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let combined = async {
        let owned = worlds_created_by(&mut conn, user_id).await?;

        let member_rows: Vec<(uuid::Uuid, String)> = sqlx::query!(
            "SELECT world_id, role FROM world_members WHERE user_id = $1",
            user_id,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| (r.world_id, r.role))
        .collect();
        let member_world_ids: Vec<uuid::Uuid> = member_rows.iter().map(|(id, _)| *id).collect();
        let member_worlds = worlds_with_ids(&mut conn, &member_world_ids).await?;

        let mut combined: Vec<(crate::models::World, String)> = owned
            .into_iter()
            .map(|w| (w, "Owner".to_string()))
            .collect();
        for world in member_worlds {
            if combined.iter().any(|(w, _)| w.id == world.id) {
                continue;
            }
            let role = member_rows
                .iter()
                .find(|(id, _)| *id == world.id)
                .map(|(_, role)| role.clone())
                .unwrap_or_else(|| "Player".to_string());
            combined.push((world, role));
        }

        Ok::<_, sqlx::Error>(combined)
    }
    .await;
    combined.map_err(|_| Error::new("Failed to query worlds"))
}

/// Testable core of `UserQuery::my_dm_worlds` — combines owned worlds with
/// worlds where the caller holds an accepted `GM` `world_members` row,
/// deduplicated (spec 010, research.md §8).
pub async fn my_dm_worlds_impl(
    state: &AppState,
    user_id: uuid::Uuid,
) -> GraphQLResult<Vec<crate::models::World>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let combined = async {
        let owned = worlds_created_by(&mut conn, user_id).await?;

        // Exactly GM, not "at least a Trusted Player": this is the list
        // of worlds the caller runs, and owned worlds were loaded above.
        let gm_world_ids = sqlx::query_scalar!(
            "SELECT world_id FROM world_members WHERE user_id = $1 AND role = $2",
            user_id,
            thunderforge_authz::Role::GameMaster.as_stored(),
        )
        .fetch_all(&mut *conn)
        .await?;

        let gm_worlds = worlds_with_ids(&mut conn, &gm_world_ids).await?;

        let mut combined = owned;
        for world in gm_worlds {
            if !combined.iter().any(|w| w.id == world.id) {
                combined.push(world);
            }
        }

        Ok::<_, sqlx::Error>(combined)
    }
    .await;
    combined.map_err(|_| Error::new("Failed to load DM worlds"))
}

#[derive(Default)]
pub struct UserQuery;

#[async_graphql::Object]
impl UserQuery {
    async fn me(&self, ctx: &Context<'_>) -> GraphQLResult<Option<GraphQLUser>> {
        let state = app_state(ctx)?;
        let user_id = authenticated_user(ctx)?.user_id;
        let user = me_impl(state, user_id).await?;
        Ok(user.map(GraphQLUser::from))
    }

    async fn my_worlds(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<GraphQLWorld>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        load_owned_worlds(state, auth_user.user_id)
            .await
            .map(|items| items.into_iter().map(GraphQLWorld::from).collect())
    }

    /// Every world the caller owns or is an accepted member of (any role),
    /// paired with their role — powers the Welcome page hub, which should
    /// show a user's full roster (owned AND joined-as-player worlds), not
    /// just `myWorlds`' owned-only list.
    async fn my_worlds_with_role(
        &self,
        ctx: &Context<'_>,
    ) -> GraphQLResult<Vec<GraphQLMyWorldEntry>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let entries = my_worlds_with_role_impl(state, auth_user.user_id).await?;
        Ok(entries
            .into_iter()
            .map(|(world, role)| GraphQLMyWorldEntry {
                world: GraphQLWorld::from(world),
                role,
            })
            .collect())
    }

    /// Spec 010 (research.md §8): worlds where the caller holds DM-level
    /// access — Owner (`created_by`) OR an accepted `GM` `world_members`
    /// row. Deliberately additive alongside `myWorlds` (which only covers
    /// `created_by`) rather than changing that query's existing behavior;
    /// used by the "Copy to World" destination picker.
    async fn my_dm_worlds(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<GraphQLWorld>> {
        let state = app_state(ctx)?;
        let user_id = authenticated_user(ctx)?.user_id;
        let worlds_list = my_dm_worlds_impl(state, user_id).await?;
        Ok(worlds_list.into_iter().map(GraphQLWorld::from).collect())
    }

    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world(
        &self,
        ctx: &Context<'_>,
        id: uuid::Uuid,
    ) -> GraphQLResult<Option<GraphQLWorld>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        load_visible_world_by_id(state, auth_user.user_id, auth_user.is_admin, id)
            .await
            .map(|item| item.map(GraphQLWorld::from))
    }

    async fn my_world_events(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<GraphQLWorldEvent>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        load_owned_world_events(state, auth_user.user_id)
            .await
            .map(|items| items.into_iter().map(GraphQLWorldEvent::from).collect())
    }

    async fn world_event(
        &self,
        ctx: &Context<'_>,
        event_id: i64,
    ) -> GraphQLResult<Option<GraphQLWorldEvent>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        load_owned_world_event_by_id(state, auth_user.user_id, event_id)
            .await
            .map(|item| item.map(GraphQLWorldEvent::from))
    }

    // async fn my_policies(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<GraphQLPolicy>> {
    //     let state = app_state(ctx)?;
    //     let auth_user = authenticated_user(ctx)?;
    //     load_owned_policies(state, auth_user.user_id)
    //         .await
    //         .map(|items| items.into_iter().map(GraphQLPolicy::from).collect())
    // }
    //
    // async fn policy(
    //     &self,
    //     ctx: &Context<'_>,
    //     policy_id: uuid::Uuid,
    // ) -> GraphQLResult<Option<GraphQLPolicy>> {
    //     let state = app_state(ctx)?;
    //     let auth_user = authenticated_user(ctx)?;
    //     load_owned_policy_by_id(state, auth_user.user_id, policy_id)
    //         .await
    //         .map(|item| item.map(GraphQLPolicy::from))
    // }

    async fn export_my_data(&self, ctx: &Context<'_>) -> GraphQLResult<GraphQLExportMyDataPayload> {
        let state = app_state(ctx)?;
        // One of the two remedies a disabled account keeps (spec 039 FR-031).
        let auth_user = crate::graphql::helpers::authenticated_user_even_if_disabled(ctx)?;
        export_user_data_payload(state, auth_user.user_id)
            .await
            .map(GraphQLExportMyDataPayload::from)
            .map_err(Error::new)
    }
}

#[cfg(test)]
mod tests {
    use super::{me_impl, my_dm_worlds_impl, my_worlds_with_role_impl};
    use crate::test_support::pg::{
        insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    #[tokio::test]
    async fn me_returns_the_matching_user_row() {
        let state = test_app_state();
        let mut conn = test_db();
        let user_id = insert_test_user(&mut conn);

        let user = me_impl(&state, user_id)
            .await
            .expect("query should not error")
            .expect("the just-inserted user should be found");

        assert_eq!(user.id, user_id);
    }

    #[tokio::test]
    async fn me_returns_none_for_an_unknown_user_id() {
        let state = test_app_state();

        let user = me_impl(&state, uuid::Uuid::now_v7())
            .await
            .expect("query should not error");

        assert!(user.is_none());
    }

    #[tokio::test]
    async fn my_dm_worlds_includes_owned_and_gm_worlds_deduplicated() {
        let state = test_app_state();
        let mut conn = test_db();
        let user_id = insert_test_user(&mut conn);
        let owned_world_id = insert_test_world(&mut conn, user_id);
        let other_owner_id = insert_test_user(&mut conn);
        let gm_world_id = insert_test_world(&mut conn, other_owner_id);
        insert_test_world_member(&mut conn, gm_world_id, user_id, "GM");
        // A world the user merely plays in (Player role) must NOT appear.
        let player_world_owner = insert_test_user(&mut conn);
        let player_world_id = insert_test_world(&mut conn, player_world_owner);
        insert_test_world_member(&mut conn, player_world_id, user_id, "Player");

        let worlds = my_dm_worlds_impl(&state, user_id)
            .await
            .expect("query should not error");

        let ids: Vec<uuid::Uuid> = worlds.iter().map(|w| w.id).collect();
        assert!(
            ids.contains(&owned_world_id),
            "owned worlds must be included"
        );
        assert!(
            ids.contains(&gm_world_id),
            "GM-role worlds must be included"
        );
        assert!(
            !ids.contains(&player_world_id),
            "worlds where the user only holds Player role must NOT be included"
        );
        assert_eq!(
            ids.len(),
            2,
            "no world should appear twice even if owned and GM somehow overlapped"
        );
    }

    #[tokio::test]
    async fn my_worlds_with_role_includes_owned_gm_and_player_worlds_with_correct_roles() {
        let state = test_app_state();
        let mut conn = test_db();
        let user_id = insert_test_user(&mut conn);
        let owned_world_id = insert_test_world(&mut conn, user_id);

        let other_owner_id = insert_test_user(&mut conn);
        let gm_world_id = insert_test_world(&mut conn, other_owner_id);
        insert_test_world_member(&mut conn, gm_world_id, user_id, "GM");

        let player_world_owner = insert_test_user(&mut conn);
        let player_world_id = insert_test_world(&mut conn, player_world_owner);
        insert_test_world_member(&mut conn, player_world_id, user_id, "Player");

        // A world this user has no relationship to must never appear.
        let stranger_id = insert_test_user(&mut conn);
        let _stranger_world_id = insert_test_world(&mut conn, stranger_id);

        let entries = my_worlds_with_role_impl(&state, user_id)
            .await
            .expect("query should not error");

        let role_of = |world_id: uuid::Uuid| -> Option<String> {
            entries
                .iter()
                .find(|(w, _)| w.id == world_id)
                .map(|(_, role)| role.clone())
        };

        assert_eq!(role_of(owned_world_id), Some("Owner".to_string()));
        assert_eq!(role_of(gm_world_id), Some("GM".to_string()));
        assert_eq!(
            role_of(player_world_id),
            Some("Player".to_string()),
            "Player-role worlds must be included, unlike my_dm_worlds"
        );
        assert_eq!(
            entries.len(),
            3,
            "only worlds the user owns or is a member of should appear"
        );
    }
}
