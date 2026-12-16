//! An actor's per-system data blob: whatever the game system says an actor
//! tracks, stored generically so the server never has to know.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult, SimpleObject};

use super::*;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::mcp::directive::mcp;

// ============================================================================
// Phase 4.8.1: Actor System Data Mutations (Generic for all systems)
// ============================================================================

#[derive(InputObject, Debug, Clone)]
pub struct GraphQLUpdateActorSystemDataInput {
    actor_id: uuid::Uuid,
    game_system_id: String,        // 'dnd5e', 'pathfinder2e', etc.
    data_type: String, // 'ability_data', 'resource_data', 'proficiency_data', 'trait_data', 'spell_data'
    data: Json<serde_json::Value>, // Raw JSON for system-specific content
}

#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLActorSystemData {
    id: uuid::Uuid,
    actor_id: uuid::Uuid,
    game_system_id: String,
    ability_data: Option<Json<serde_json::Value>>,
    resource_data: Option<Json<serde_json::Value>>,
    proficiency_data: Option<Json<serde_json::Value>>,
    trait_data: Option<Json<serde_json::Value>>,
    spell_data: Option<Json<serde_json::Value>>,
    created_at: chrono::NaiveDateTime,
    updated_at: chrono::NaiveDateTime,
}

impl From<crate::models::ActorSystemData> for GraphQLActorSystemData {
    fn from(data: crate::models::ActorSystemData) -> Self {
        Self {
            id: data.id,
            actor_id: data.actor_id,
            game_system_id: data.game_system_id,
            ability_data: data.ability_data.map(Json),
            resource_data: data.resource_data.map(Json),
            proficiency_data: data.proficiency_data.map(Json),
            trait_data: data.trait_data.map(Json),
            spell_data: data.spell_data.map(Json),
            created_at: data.created_at,
            updated_at: data.updated_at,
        }
    }
}

/// GraphQL event for actor system data changes (used in subscriptions)
/// Emitted from pg_notify backplane via PostgreSQL trigger
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLActorSystemDataEvent {
    pub id: uuid::Uuid,
    pub actor_id: uuid::Uuid,
    pub game_system_id: String,
    pub event_type: String, // "INSERT", "UPDATE", "DELETE"
    pub ability_data: Option<Json<serde_json::Value>>,
    pub resource_data: Option<Json<serde_json::Value>>,
    pub proficiency_data: Option<Json<serde_json::Value>>,
    pub trait_data: Option<Json<serde_json::Value>>,
    pub spell_data: Option<Json<serde_json::Value>>,
    pub updated_at: chrono::NaiveDateTime,
}

#[derive(Default)]
pub struct ActorSystemDataMutation;

#[async_graphql::Object]
impl ActorSystemDataMutation {
    /// Generic mutation for updating system-specific actor data
    /// Validates against manifest schema for the system
    /// 🎮📤 Phase 4.8.1: Client sends mutation to update game-specific stats
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn update_actor_system_data(
        &self,
        ctx: &Context<'_>,
        input: GraphQLUpdateActorSystemDataInput,
    ) -> GraphQLResult<GraphQLActorSystemData> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let user_id = auth_user.user_id;

        let actor_id = input.actor_id;
        let game_system_id = input.game_system_id.clone();
        let data_type = input.data_type.clone();
        let data_value = input.data.0.clone();
        let now = Utc::now().naive_utc();

        // Spec 010 (research.md §4): authorization moved from the old
        // single-owner `world_actors.owned_by` check to the real
        // Viewer/Editor/Owner permission model — Editor-or-Owner
        // effective permission required (the DM always qualifies). This
        // must happen (and be awaited) before the DB connection below is
        // obtained — PgConnection is not held-across-`.await` safe in
        // this codebase's usage pattern (see `world_membership.rs`).
        crate::auth::actor_permissions::require_actor_permission(
            state,
            user_id,
            auth_user.is_admin,
            actor_id,
            crate::graphql::types::ActorPermissionLevel::Editor,
        )
        .await?;
        refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;

        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let failed = |e: String| Error::new(format!("Failed to upsert actor system data: {}", e));

        // Permission already verified above; just load the actor.
        let actor_system = sqlx::query_scalar!(
            "SELECT game_system_id FROM world_actors WHERE id = $1 LIMIT 1",
            actor_id
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| failed(format!("Failed to load actor: {}", e)))?
        .ok_or_else(|| failed("Actor not found".to_string()))?;

        // 2. Validate: Actor's game_system_id must match the mutation's game_system_id
        if actor_system.as_ref() != Some(&game_system_id) {
            return Err(failed(
                "Game system mismatch: actor is not configured for this system".to_string(),
            ));
        }

        // 3. Validate data_type and use registry-based validators
        if !matches!(
            data_type.as_str(),
            "ability_data" | "resource_data" | "proficiency_data" | "trait_data" | "spell_data"
        ) {
            return Err(failed("Unknown data_type".to_string()));
        }

        // 🔔 C2: Call system registry to validate data using game system's validators
        crate::systems::validate_actor_system_data(&game_system_id, &data_type, &data_value)
            .map_err(|e| failed(format!("Validation failed: {}", e)))?;

        // 4. UPSERT actor system data with appropriate column
        use crate::models::ActorSystemData;
        let upserted_data = match data_type.as_str() {
            "ability_data" => {
                sqlx::query_as!(
                    ActorSystemData,
                    "INSERT INTO world_actor_system_data
                         (actor_id, game_system_id, ability_data, created_by, updated_by)
                     VALUES ($1, $2, $3, $4, $4)
                     ON CONFLICT (actor_id) DO UPDATE SET
                         ability_data = $3, updated_by = $4, updated_at = $5
                     RETURNING id, actor_id, game_system_id, ability_data, resource_data,
                               proficiency_data, trait_data, spell_data, created_by,
                               updated_by, created_at, updated_at",
                    actor_id,
                    game_system_id,
                    data_value,
                    user_id,
                    now,
                )
                .fetch_one(&mut *conn)
                .await
            }
            "resource_data" => {
                sqlx::query_as!(
                    ActorSystemData,
                    "INSERT INTO world_actor_system_data
                         (actor_id, game_system_id, resource_data, created_by, updated_by)
                     VALUES ($1, $2, $3, $4, $4)
                     ON CONFLICT (actor_id) DO UPDATE SET
                         resource_data = $3, updated_by = $4, updated_at = $5
                     RETURNING id, actor_id, game_system_id, ability_data, resource_data,
                               proficiency_data, trait_data, spell_data, created_by,
                               updated_by, created_at, updated_at",
                    actor_id,
                    game_system_id,
                    data_value,
                    user_id,
                    now,
                )
                .fetch_one(&mut *conn)
                .await
            }
            "proficiency_data" => {
                sqlx::query_as!(
                    ActorSystemData,
                    "INSERT INTO world_actor_system_data
                         (actor_id, game_system_id, proficiency_data, created_by, updated_by)
                     VALUES ($1, $2, $3, $4, $4)
                     ON CONFLICT (actor_id) DO UPDATE SET
                         proficiency_data = $3, updated_by = $4, updated_at = $5
                     RETURNING id, actor_id, game_system_id, ability_data, resource_data,
                               proficiency_data, trait_data, spell_data, created_by,
                               updated_by, created_at, updated_at",
                    actor_id,
                    game_system_id,
                    data_value,
                    user_id,
                    now,
                )
                .fetch_one(&mut *conn)
                .await
            }
            "trait_data" => {
                sqlx::query_as!(
                    ActorSystemData,
                    "INSERT INTO world_actor_system_data
                         (actor_id, game_system_id, trait_data, created_by, updated_by)
                     VALUES ($1, $2, $3, $4, $4)
                     ON CONFLICT (actor_id) DO UPDATE SET
                         trait_data = $3, updated_by = $4, updated_at = $5
                     RETURNING id, actor_id, game_system_id, ability_data, resource_data,
                               proficiency_data, trait_data, spell_data, created_by,
                               updated_by, created_at, updated_at",
                    actor_id,
                    game_system_id,
                    data_value,
                    user_id,
                    now,
                )
                .fetch_one(&mut *conn)
                .await
            }
            "spell_data" => {
                sqlx::query_as!(
                    ActorSystemData,
                    "INSERT INTO world_actor_system_data
                         (actor_id, game_system_id, spell_data, created_by, updated_by)
                     VALUES ($1, $2, $3, $4, $4)
                     ON CONFLICT (actor_id) DO UPDATE SET
                         spell_data = $3, updated_by = $4, updated_at = $5
                     RETURNING id, actor_id, game_system_id, ability_data, resource_data,
                               proficiency_data, trait_data, spell_data, created_by,
                               updated_by, created_at, updated_at",
                    actor_id,
                    game_system_id,
                    data_value,
                    user_id,
                    now,
                )
                .fetch_one(&mut *conn)
                .await
            }
            _ => return Err(failed("Invalid data type".to_string())),
        }
        .map_err(|e| failed(e.to_string()))?;

        eprintln!(
            "[Phase4.8.1✅] updateActorSystemData complete: actor_id={}, system={}, data_type={}",
            actor_id, game_system_id, data_type
        );

        // Spec 045 FR-067: tell the world the sheet moved.
        //
        // Nothing announced a sheet edit before this, so a character who
        // gained darkvision kept their old sight on every board until somebody
        // reloaded. Best-effort, like every other announcement: the data is
        // written, and a failed notify is a stale board rather than a lost
        // edit.
        if let Ok(Some(world_id)) = sqlx::query_scalar!(
            "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
            actor_id
        )
        .fetch_optional(&mut *conn)
        .await
        {
            let _ = crate::world_events::record_world_event_pg(
                &mut conn,
                world_id,
                crate::world_events::EVENT_CODE_ACTOR_SHEET_CHANGED,
                Some(serde_json::json!({
                    "action": "changed",
                    "actorId": actor_id,
                    "dataType": data_type,
                })),
                user_id,
            )
            .await;
        }

        Ok(GraphQLActorSystemData::from(upserted_data))
    }
}

// Query structs moved to queries modules (Phase 4.9.Z Step 5)
