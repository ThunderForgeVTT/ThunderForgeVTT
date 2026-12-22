//! `makeAttack`, `resolveOffer`, the auto-apply settings, and what an ability
//! or item is as an attack (spec 046 contracts/fight.md §1, ADR-101).
//!
//! The rules are `crate::combat`'s; this file is who may reach them and what
//! they are told. Every mutation here refuses while the world's play is paused
//! (C10), and each is listed in `play_pause_surface_tables.rs`.

use crate::mcp::directive::mcp;
use async_graphql::{Context, Error, InputObject, Object, Result as GraphQLResult};
use rand::SeedableRng;
use uuid::Uuid;

use crate::auth::world_membership::{is_dm_of_world, is_dm_of_world_on};
use crate::combat::records::OfferRecord;
use crate::graphql::mutations_combat::GraphQLCombat;
use crate::graphql::types::GraphQLWorld;
use crate::graphql::types::types_attacks::{
    AttackFieldsInput, AttackInput, GraphQLAttack, GraphQLOffer, Sights, attacks_by_ids_pg,
    build_attacks_pg, build_offers_pg,
};
use crate::graphql::{app_state, authenticated_user};
use crate::models::World;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;
use crate::world_system_settings::{manifest_of_system, system_of_world_pg};
use async_graphql::ErrorExtensions;
use thunderforge_rules::manifest::{CombatRules, CriticalDamage};

/// Testable core of `makeAttack`, with the RNG injected.
pub async fn make_attack_impl<R: rand::Rng + Send + 'static>(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: AttackInput,
    mut rng: R,
) -> GraphQLResult<Vec<GraphQLAttack>> {
    let systems_dir = &state.directories.systems_dir;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let made = crate::combat::attack::make_attack_pg(
        &mut conn,
        systems_dir,
        user_id,
        is_admin,
        &input.into_request()?,
        &mut rng,
    )
    .await?;
    // Spec 123 US8: the world's Discord channel hears the attack's rolls.
    crate::discord::post_sources::attacks_made(&mut conn, state, made.world_id, &made.attack_ids)
        .await;
    let records = attacks_by_ids_pg(&mut conn, &made.attack_ids)
        .await
        .map_err(|_| Error::new("Failed to load attack"))?;
    let mut ordered = Vec::with_capacity(records.len());
    for id in &made.attack_ids {
        if let Some(record) = records.iter().find(|r| r.id == *id) {
            ordered.push(record.clone());
        }
    }
    let mut sights = Sights::new(systems_dir, user_id, is_admin);
    build_attacks_pg(&mut conn, &mut sights, ordered)
        .await
        .map_err(|e| Error::new(format!("Failed to read attack: {e}")))
}

pub async fn resolve_offer_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    offer_id: Uuid,
    take: bool,
) -> GraphQLResult<GraphQLOffer> {
    let systems_dir = &state.directories.systems_dir;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let offer: OfferRecord = crate::combat::offers::resolve_offer_pg(
        &mut conn,
        systems_dir,
        user_id,
        is_admin,
        offer_id,
        take,
    )
    .await?;
    let mut sights = Sights::new(systems_dir, user_id, is_admin);
    build_offers_pg(&mut conn, &mut sights, vec![offer])
        .await
        .map_err(|e| Error::new(format!("Failed to read offer: {e}")))?
        .pop()
        .ok_or_else(|| Error::new("Failed to read offer"))
}

#[derive(InputObject, Debug, Clone)]
pub struct UpdateWorldAutoApplyNpcDamageInput {
    pub world_id: Uuid,
    pub enabled: bool,
}

/// The world's auto-apply default (FR-006). Game Master only.
pub async fn update_world_auto_apply_npc_damage_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: UpdateWorldAutoApplyNpcDamageInput,
) -> GraphQLResult<GraphQLWorld> {
    if !is_dm_of_world(state, user_id, is_admin, input.world_id).await? {
        return Err(Error::new(
            "Only the Game Master may change whether damage to their NPCs is applied automatically",
        ));
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let world_id = input.world_id;
    let enabled = input.enabled;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let updated = sqlx::query_as!(
        World,
        "UPDATE worlds SET auto_apply_npc_damage = $2 WHERE id = $1
         RETURNING id, name, description, game_system_id, interface_pack_id, created_by,
                   updated_by, created_at, updated_at, session_notes,
                   allow_player_created_actors, genie_resource_carryover_enabled,
                   default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                   allow_player_actor_art, rolls_cleared_at, players_recap,
                   players_recap_updated_at, link_previews",
        world_id,
        enabled,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to update the auto-apply setting"))?;
    Ok(GraphQLWorld::from(updated))
}

/// This encounter's auto-apply override; `None` goes back to the world's.
/// Game Master only.
pub async fn set_combat_auto_apply_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    combat_id: Uuid,
    enabled: Option<bool>,
) -> GraphQLResult<GraphQLCombat> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_combats WHERE id = $1",
        combat_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load combat"))?
    .ok_or_else(|| Error::new("Combat not found"))?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, world_id).await {
        return Err(Error::new(
            "Only the Game Master may change auto-apply for an encounter",
        ));
    }

    refuse_if_paused_pg(&mut conn, world_id).await?;
    let systems_dir = &state.directories.systems_dir;
    async {
        use crate::graphql::mutations_combat::{
            combat_world_pg, load_combat_pg, touch_and_broadcast_pg,
        };
        sqlx::query!(
            "UPDATE world_combats SET auto_apply = $2 WHERE id = $1",
            combat_id,
            enabled,
        )
        .execute(&mut *conn)
        .await
        .map_err(|e| format!("Failed to update combat: {e}"))?;
        touch_and_broadcast_pg(&mut conn, combat_id, world_id, user_id).await?;
        let combat = combat_world_pg(&mut conn, combat_id).await?;
        load_combat_pg(&mut conn, systems_dir, combat, user_id, is_admin).await
    }
    .await
    .map_err(Error::new)
}

/// Which content row `set_attack_fields_impl` writes.
#[derive(Clone, Copy, Debug)]
pub enum AttackFieldsOwner {
    Ability(Uuid),
    Item(Uuid),
}

/// What an ability or item is as an attack (research R2). Requires Editor,
/// as editing the rest of it does.
pub async fn set_attack_fields_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    owner: AttackFieldsOwner,
    input: AttackFieldsInput,
) -> GraphQLResult<bool> {
    use crate::graphql::types::ActorPermissionLevel;
    input.check().map_err(Error::new)?;
    let world_id = match owner {
        AttackFieldsOwner::Ability(id) => {
            crate::auth::ability_permissions::require_ability_permission(
                state,
                user_id,
                is_admin,
                id,
                ActorPermissionLevel::Editor,
            )
            .await?;
            sqlx::query_scalar!("SELECT world_id FROM world_abilities WHERE id = $1", id)
                .fetch_one(&state.pg)
                .await
                .map_err(|_| Error::new("Ability not found"))?
        }
        AttackFieldsOwner::Item(id) => {
            crate::auth::item_permissions::require_item_permission(
                state,
                user_id,
                is_admin,
                id,
                ActorPermissionLevel::Editor,
            )
            .await?;
            sqlx::query_scalar!("SELECT world_id FROM world_items WHERE id = $1", id)
                .fetch_one(&state.pg)
                .await
                .map_err(|_| Error::new("Item not found"))?
        }
    };

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let systems_dir = &state.directories.systems_dir;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    // A multiattack names abilities of the same world, and never itself.
    let named: Vec<Uuid> = input.multiattack.clone();
    if !named.is_empty() {
        let found = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_abilities
               WHERE id = ANY($1) AND world_id = $2"#,
            &named[..],
            world_id,
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to check the multiattack"))?;
        let distinct: std::collections::HashSet<&Uuid> = named.iter().collect();
        if found as usize != distinct.len() {
            return Err(Error::new(
                "A multiattack can only name abilities in this world",
            ));
        }
        if let AttackFieldsOwner::Ability(id) = owner
            && named.contains(&id)
        {
            return Err(Error::new("A multiattack cannot name itself"));
        }
    }
    let multiattack: Vec<Option<Uuid>> = named.into_iter().map(Some).collect();
    // Spec 084 research R6: an item's properties are the pack's ids.
    let properties: Option<Vec<Option<String>>> = match (&input.properties, owner) {
        (None, _) => None,
        (Some(given), AttackFieldsOwner::Ability(_)) if given.is_empty() => None,
        (Some(_), AttackFieldsOwner::Ability(_)) => {
            return Err(Error::new(crate::combat::item_properties::ONLY_AN_ITEM));
        }
        (Some(given), AttackFieldsOwner::Item(_)) => {
            let system =
                sqlx::query_scalar!("SELECT game_system_id FROM worlds WHERE id = $1", world_id)
                    .fetch_one(&mut *conn)
                    .await
                    .map_err(|_| Error::new("World not found"))?;
            let declared = system
                .map(|id| {
                    crate::combat::item_properties::item_properties_for_system(systems_dir, &id)
                })
                .unwrap_or_default();
            let kept = crate::combat::item_properties::checked_properties(&declared, given)
                .map_err(Error::new)?;
            Some(kept.into_iter().map(Some).collect())
        }
    };
    let cost = input.action_cost.as_db_str();
    let now = chrono::Utc::now().naive_utc();
    let written = match owner {
        AttackFieldsOwner::Ability(id) => sqlx::query!(
            "UPDATE world_abilities SET reach = $2, range_normal = $3, range_long = $4,
                 needs_line_of_sight = $5, action_cost = $6, legendary_cost = $7,
                 multiattack = $8, updated_by = $9, updated_at = $10
             WHERE id = $1",
            id,
            input.reach,
            input.range_normal,
            input.range_long,
            input.needs_line_of_sight,
            cost,
            input.legendary_cost,
            &multiattack as &[Option<Uuid>],
            user_id,
            now,
        )
        .execute(&mut *conn)
        .await
        .map(|done| done.rows_affected()),
        AttackFieldsOwner::Item(id) => {
            match sqlx::query!(
                "UPDATE world_items SET reach = $2, range_normal = $3, range_long = $4,
                     needs_line_of_sight = $5, action_cost = $6, legendary_cost = $7,
                     multiattack = $8, updated_at = $9
                 WHERE id = $1",
                id,
                input.reach,
                input.range_normal,
                input.range_long,
                input.needs_line_of_sight,
                cost,
                input.legendary_cost,
                &multiattack as &[Option<Uuid>],
                now,
            )
            .execute(&mut *conn)
            .await
            {
                Ok(done) => match &properties {
                    Some(properties) => sqlx::query!(
                        "UPDATE world_items SET properties = $2 WHERE id = $1",
                        id,
                        properties as &[Option<String>],
                    )
                    .execute(&mut *conn)
                    .await
                    .map(|done| done.rows_affected()),
                    None => Ok(done.rows_affected()),
                },
                Err(e) => Err(e),
            }
        }
    }
    .map_err(|e| Error::new(format!("Failed to save the attack: {e}")))?;
    Ok(written == 1)
}

#[derive(Default)]
pub struct AttackMutation;

#[Object]
impl AttackMutation {
    /// Make an attack against a target, or at nothing (spec 046 US1).
    ///
    /// Rolled and judged on the server. A player is refused on somebody
    /// else's turn unless it is a reaction; a hit's damage is offered to
    /// whoever controls the target. Several attacks for a multiattack.
    async fn make_attack(
        &self,
        ctx: &Context<'_>,
        input: AttackInput,
    ) -> GraphQLResult<Vec<GraphQLAttack>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        // The same RNG `rollDice` uses, for the same reason (ADR-044).
        let rng = rand::rngs::StdRng::from_rng(&mut rand::rng());
        crate::staged_content::report::on_refusal(
            ctx,
            state,
            user.user_id,
            "makeAttack",
            make_attack_impl(state, user.user_id, user.is_admin, input, rng).await,
        )
        .await
    }

    /// Take or decline an offer, once. By a controller of its creature, or a
    /// Game Master on their behalf.
    async fn resolve_offer(
        &self,
        ctx: &Context<'_>,
        offer_id: Uuid,
        take: bool,
    ) -> GraphQLResult<GraphQLOffer> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        resolve_offer_impl(state, user.user_id, user.is_admin, offer_id, take).await
    }

    /// Whether hits on NPCs the Game Master runs are applied without an
    /// offer, by default, in this world. Off unless switched on.
    async fn update_world_auto_apply_npc_damage(
        &self,
        ctx: &Context<'_>,
        input: UpdateWorldAutoApplyNpcDamageInput,
    ) -> GraphQLResult<GraphQLWorld> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        update_world_auto_apply_npc_damage_impl(state, user.user_id, user.is_admin, input).await
    }

    /// Spec 126 (R7b, FR-008): how a critical hit's damage is computed in
    /// this world; null returns to the system's default. Game Master only;
    /// refused with `NO_CRITICALS` when the system declares none.
    async fn update_world_critical_damage(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        mode: Option<GraphQLCriticalDamage>,
    ) -> GraphQLResult<GraphQLWorld> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        update_world_critical_damage_impl(state, user.user_id, user.is_admin, world_id, mode).await
    }

    /// Override auto-apply for one encounter; null returns to the world's.
    async fn set_combat_auto_apply(
        &self,
        ctx: &Context<'_>,
        combat_id: Uuid,
        enabled: Option<bool>,
    ) -> GraphQLResult<GraphQLCombat> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_combat_auto_apply_impl(state, user.user_id, user.is_admin, combat_id, enabled).await
    }

    /// What an ability is as an attack: reach, range, line of sight, cost and
    /// multiattack.
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("ability".to_owned())))]
    async fn set_ability_attack(
        &self,
        ctx: &Context<'_>,
        ability_id: Uuid,
        attack: AttackFieldsInput,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_attack_fields_impl(
            state,
            user.user_id,
            user.is_admin,
            AttackFieldsOwner::Ability(ability_id),
            attack,
        )
        .await
    }

    /// What an item is as an attack.
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn set_item_attack(
        &self,
        ctx: &Context<'_>,
        item_id: Uuid,
        attack: AttackFieldsInput,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        set_attack_fields_impl(
            state,
            user.user_id,
            user.is_admin,
            AttackFieldsOwner::Item(item_id),
            attack,
        )
        .await
    }
}

#[cfg(test)]
#[path = "mutations_attacks_tests.rs"]
mod tests;

/// Spec 126 R7b: how a critical hit's damage is computed in a world.
#[derive(async_graphql::Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "CriticalDamage")]
pub enum GraphQLCriticalDamage {
    /// The damage dice rolled twice, modifiers once.
    RollDiceTwice,
    /// The damage rolled once and its total doubled.
    DoubleTotal,
}

/// A world's critical damage mode, and whether it is the system's default.
#[derive(async_graphql::SimpleObject, Clone, Debug, PartialEq, Eq)]
pub struct CriticalDamageSetting {
    pub mode: GraphQLCriticalDamage,
    pub is_default: bool,
}

impl From<CriticalDamage> for GraphQLCriticalDamage {
    fn from(mode: CriticalDamage) -> Self {
        match mode {
            CriticalDamage::RollDiceTwice => Self::RollDiceTwice,
            CriticalDamage::DoubleTotal => Self::DoubleTotal,
        }
    }
}

impl From<GraphQLCriticalDamage> for CriticalDamage {
    fn from(mode: GraphQLCriticalDamage) -> Self {
        match mode {
            GraphQLCriticalDamage::RollDiceTwice => Self::RollDiceTwice,
            GraphQLCriticalDamage::DoubleTotal => Self::DoubleTotal,
        }
    }
}

/// The critical damage mode the world's system declares as its default;
/// `None` when it declares no criticals (or the world has no system).
async fn system_critical_default_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
) -> Result<Option<CriticalDamage>, sqlx::Error> {
    let Some(system_id) = system_of_world_pg(conn, world_id).await? else {
        return Ok(None);
    };
    Ok(manifest_of_system(systems_dir, &system_id)
        .map(|manifest| CombatRules::from_manifest(&manifest))
        .and_then(|rules| rules.critical)
        .map(|critical| critical.damage))
}

/// The world's effective critical damage mode; `None` when its system
/// declares no criticals.
pub async fn critical_damage_of_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
) -> Result<Option<CriticalDamageSetting>, sqlx::Error> {
    let Some(default) = system_critical_default_pg(conn, systems_dir, world_id).await? else {
        return Ok(None);
    };
    let chosen = sqlx::query_scalar!("SELECT critical_damage FROM worlds WHERE id = $1", world_id)
        .fetch_optional(&mut *conn)
        .await?
        .flatten()
        .and_then(|mode| CriticalDamage::from_str_opt(&mode));
    let mode = chosen.unwrap_or(default);
    Ok(Some(CriticalDamageSetting {
        mode: mode.into(),
        is_default: mode == default,
    }))
}

/// Set the world's critical damage mode; `None` returns to the system's
/// default. Game Master only; `NO_CRITICALS` when the system has none.
pub async fn update_world_critical_damage_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    mode: Option<GraphQLCriticalDamage>,
) -> GraphQLResult<GraphQLWorld> {
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the Game Master may choose how critical damage is rolled",
        ));
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    // Before anything else is looked at, as every world setup write is.
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let systems_dir = &state.directories.systems_dir;
    let default = system_critical_default_pg(&mut conn, systems_dir, world_id)
        .await
        .map_err(|_| Error::new("Failed to read the world's system"))?;
    if default.is_none() {
        return Err(Error::new("This world's system declares no critical hits")
            .extend_with(|_, ext| ext.set("code", "NO_CRITICALS")));
    }
    let stored = mode.map(|mode| CriticalDamage::from(mode).as_str());
    let updated = sqlx::query_as!(
        World,
        "UPDATE worlds SET critical_damage = $2 WHERE id = $1
         RETURNING id, name, description, game_system_id, interface_pack_id, created_by,
                   updated_by, created_at, updated_at, session_notes,
                   allow_player_created_actors, genie_resource_carryover_enabled,
                   default_scene_grid_type, active_scene_id, auto_apply_npc_damage,
                   allow_player_actor_art, rolls_cleared_at, players_recap,
                   players_recap_updated_at, link_previews",
        world_id,
        stored,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to update the critical damage setting"))?;
    Ok(GraphQLWorld::from(updated))
}
