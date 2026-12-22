//! `worldSystemConditions`, `applyActorCondition` and `clearActorCondition`
//! (spec 067 Story 4).
//!
//! Any member may read what the world's system declares: a marker on the
//! board means nothing to a player who cannot look up what it stands for.
//! Only a Game Master may put a character under a condition or lift one.
//!
//! What a character *is* under is not read here. It rides on the character's
//! tokens (`GraphQLToken.conditions`), so it reaches exactly the clients
//! those tokens reach and there is no second rule to keep in step.

use crate::mcp::directive::mcp;
use async_graphql::{Context, Error, Object, Result as GraphQLResult, SimpleObject};
use uuid::Uuid;

use thunderforge_pack_system_spec::conditions::SystemCondition;

use crate::actor_conditions::{
    announce_changed_pg, apply_pg, clear_pg, declarations_for_system, held_by_actor_pg,
};
use crate::auth::world_membership::{actor_in_world_pg, is_dm_of_world_on};
use crate::graphql::types_scene::TokenCondition;
use crate::graphql::{app_state, authenticated_user};
use crate::state::AppState;
use crate::world_system_settings::system_of_world_pg;

/// One condition the world's system declares.
#[derive(SimpleObject, Debug, Clone)]
pub struct WorldSystemCondition {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    /// The marker's shape, from the host's list.
    pub glyph: String,
    /// The marker's colour, as a token the client's theme resolves.
    pub color: String,
    /// Spec 126 (R4): the highest level, for a condition applied again to
    /// deepen it. Null for a condition without levels.
    pub max_level: Option<i32>,
    /// Spec 126 (US1-6): the parts of its rule left to the table, in the
    /// system's words, shown wherever it is in play.
    pub ruling: Vec<WorldSystemConditionRuling>,
    /// Spec 126 (R12): how much of it runs, with a Game Master's mark.
    pub rules_status: crate::graphql::rules::GraphQLRulesStatus,
}

/// One part of a condition's rule the engine leaves to people.
#[derive(SimpleObject, Debug, Clone)]
pub struct WorldSystemConditionRuling {
    pub id: String,
    pub text: String,
}

impl From<SystemCondition> for WorldSystemCondition {
    fn from(condition: SystemCondition) -> Self {
        let rules_status = crate::graphql::rules::GraphQLRulesStatus::of(
            thunderforge_rules::status::of_condition(condition.effects.as_ref(), None),
            None,
        );
        Self {
            rules_status,
            max_level: condition.levels.map(|levels| i32::from(levels.max)),
            ruling: condition
                .effects
                .map(|effects| effects.ruling)
                .unwrap_or_default()
                .into_iter()
                .map(|item| WorldSystemConditionRuling {
                    id: item.id,
                    text: item.text,
                })
                .collect(),
            id: condition.id,
            label: condition.label,
            description: condition.description,
            glyph: condition.marker.glyph.as_str().to_string(),
            color: condition.marker.color.as_str().to_string(),
        }
    }
}

#[derive(Default)]
pub struct ActorConditionsQuery;

#[Object]
impl ActorConditionsQuery {
    /// The conditions this world's game system declares, in its own order.
    /// Empty when the world has no system or the system declares none.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_system_conditions(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<WorldSystemCondition>> {
        let user = authenticated_user(ctx)?;
        let (user_id, is_admin) = (user.user_id, user.is_admin);
        let state = app_state(ctx)?;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;

        let actor = actor_in_world_pg(&mut conn, user_id, is_admin, world_id).await;
        if actor.role.is_none() && !actor.is_site_admin {
            return Err(Error::new("Not a member of this world"));
        }
        let Some(system_id) = system_of_world_pg(&mut conn, world_id)
            .await
            .map_err(|_| Error::new("World not found"))?
        else {
            return Ok(Vec::new());
        };
        let marks = crate::rules::coverage::marks_pg(&mut conn, world_id)
            .await
            .map_err(|_| Error::new("Failed to read the rules marks"))?;
        Ok(
            declarations_for_system(&state.directories.systems_dir, &system_id)
                .into_iter()
                .map(|condition| {
                    let mark = marks
                        .get(&("condition".to_string(), condition.id.clone()))
                        .cloned();
                    let status = thunderforge_rules::status::of_condition(
                        condition.effects.as_ref(),
                        mark.as_deref(),
                    );
                    let mut out = WorldSystemCondition::from(condition);
                    out.rules_status = crate::graphql::rules::GraphQLRulesStatus::of(status, None);
                    out
                })
                .collect(),
        )
    }
}

#[derive(Default)]
pub struct ActorConditionsMutation;

#[Object]
impl ActorConditionsMutation {
    /// Put a character under a condition its world's system declares. Game
    /// Master only. Answers with every condition the character is now under.
    ///
    /// Spec 126 (R4): for a levelled condition, `level` sets the level
    /// (clamped to the system's maximum); without it, applying it again
    /// raises it by one. Ignored for a condition without levels.
    async fn apply_actor_condition(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        condition_id: String,
        level: Option<i32>,
    ) -> GraphQLResult<Vec<TokenCondition>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        change_condition_impl(
            state,
            user.user_id,
            user.is_admin,
            actor_id,
            condition_id,
            Change::Apply(level.map(|level| level.clamp(1, 20) as u8)),
        )
        .await
    }

    /// Lift a condition from a character. Game Master only. Answers with
    /// every condition the character is still under.
    async fn clear_actor_condition(
        &self,
        ctx: &Context<'_>,
        actor_id: Uuid,
        condition_id: String,
    ) -> GraphQLResult<Vec<TokenCondition>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        change_condition_impl(
            state,
            user.user_id,
            user.is_admin,
            actor_id,
            condition_id,
            Change::Clear,
        )
        .await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// With the level to set, for a levelled condition.
    Apply(Option<u8>),
    Clear,
}

/// Answered as not found for anyone who does not run the actor's world, as
/// `setActorVisibleToPlayers` is: a refusal that named the actor would tell a
/// player that a creature hidden from them exists.
pub async fn change_condition_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    condition_id: String,
    change: Change,
) -> GraphQLResult<Vec<TokenCondition>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let world_id = sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", actor_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to load actor"))?
        .ok_or_else(|| Error::new("Actor not found"))?;
    if !is_dm_of_world_on(&mut conn, user_id, is_admin, world_id).await {
        return Err(Error::new("Actor not found"));
    }

    let systems_dir = &state.directories.systems_dir;
    // What a character is under changes how they play, which is what
    // pausing stops. Before any write (ADR-100).
    crate::play_pause::gate::refuse_if_paused_pg(&mut conn, world_id).await?;

    match change {
        Change::Apply(level) => {
            let system_id = system_of_world_pg(&mut conn, world_id)
                .await
                .map_err(|_| Error::new("World not found"))?
                .ok_or_else(|| Error::new("This world has no game system"))?;
            let declared = declarations_for_system(systems_dir, &system_id)
                .iter()
                .any(|declaration| declaration.id == condition_id);
            if !declared {
                return Err(Error::new(format!(
                    "This world's system has no condition \"{condition_id}\""
                )));
            }
            apply_pg(
                &mut conn,
                systems_dir,
                actor_id,
                &condition_id,
                user_id,
                level,
            )
            .await
            .map_err(|e| Error::new(format!("Failed to apply the condition: {e}")))?;
            // Spec 126 R9: an incapacitated caster is offered the end of
            // what it concentrates on.
            crate::combat::effects::after_condition_pg(&mut conn, systems_dir, actor_id, user_id)
                .await?;
        }
        Change::Clear => {
            clear_pg(&mut conn, actor_id, &condition_id)
                .await
                .map_err(|e| Error::new(format!("Failed to clear the condition: {e}")))?;
        }
    }

    announce_changed_pg(&mut conn, world_id, actor_id, user_id).await;

    Ok(held_by_actor_pg(&mut conn, systems_dir, actor_id)
        .await
        .map_err(|e| Error::new(format!("Failed to read the actor's conditions: {e}")))?
        .into_iter()
        .map(TokenCondition::from)
        .collect())
}

#[cfg(test)]
#[path = "actor_conditions_tests.rs"]
mod tests;
