//! `abilityVocabulary(worldId)` — what this world calls its abilities.
//!
//! Spec 033 FR-003 to FR-006, FR-011a. One assembled answer, so that every
//! surface naming an ability type uses the same word for it. Six web
//! components used to read the manifest and cast `abilityFacets` themselves;
//! FR-006 requires all of them to agree, and six readers is six chances not
//! to.
//!
//! Readable by any world member. The vocabulary is not secret — FR-010 says
//! the tab set and its labels are identical for GMs and players, and only the
//! abilities within them differ.

use async_graphql::{Context, Object, Result as GraphQLResult};
use uuid::Uuid;

use crate::ability_vocabulary::{AbilityVocabulary, for_system};
use crate::auth::world_membership::require_world_member_pg;
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;

#[derive(Default)]
pub struct AbilityVocabularyQuery;

#[Object]
impl AbilityVocabularyQuery {
    /// The umbrella term and the ability types this world presents.
    ///
    /// Assembled per world rather than per system, because FR-011a makes
    /// *presence* depend on what the world holds: a built-in the active system
    /// never mentions still gets a tab if the world has one of them, so no
    /// ability is ever hidden by the rule that stops a 5e world carrying empty
    /// "Powers" and "Talents".
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn ability_vocabulary(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<AbilityVocabulary> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| async_graphql::Error::new("Failed to get DB connection"))?;

        // The world's system, and the classifications it actually holds. Both
        // on one connection: the second is what FR-011a turns on, and asking
        // for it separately would be two round trips to answer one question.
        let (system_id, in_use) = async {
            // Membership first, on the same connection: the vocabulary is not
            // secret between a world's members (FR-010), but it is not for
            // people who are not in the world.
            require_world_member_pg(&mut conn, user_id, world_id)
                .await
                .map_err(|_| sqlx::Error::RowNotFound)?;

            let system_id: Option<String> = sqlx::query_scalar!(
                "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
                world_id
            )
            .fetch_one(&mut *conn)
            .await?;

            let in_use: Vec<String> = sqlx::query_scalar!(
                "SELECT DISTINCT classification FROM world_abilities WHERE world_id = $1",
                world_id
            )
            .fetch_all(&mut *conn)
            .await?;

            Ok::<_, sqlx::Error>((system_id, in_use))
        }
        .await
        .map_err(|_| async_graphql::Error::new("Failed to read the world's abilities"))?;

        Ok(for_system(
            &state.directories.systems_dir,
            system_id.as_deref(),
            &in_use,
        ))
    }
}
