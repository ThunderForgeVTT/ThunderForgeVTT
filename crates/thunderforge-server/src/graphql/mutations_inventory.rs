//! Spec 013: Actor inventory management (`addItemToInventory`,
//! `adjustInventoryQuantity`, `removeInventoryEntry`). Permissioned
//! against the ACTOR's ownership block, not the item's (FR-013,
//! spec Assumptions). See contracts/graphql-inventory.md.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
// Diesel stays only for `upsert_inventory_entry`, which area D's reward
// grants still call on a Diesel connection (spec 109; gone in Phase 5).
use diesel::prelude::*;
use sqlx::Connection as _;
use uuid::Uuid;

use crate::auth::actor_permissions::require_actor_permission;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::graphql::types::{ActorPermissionLevel, GraphQLInventoryEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::ActorInventoryEntry;
use crate::schema::{world_actor_inventory, world_items};
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct AddItemToInventoryInput {
    pub actor_id: Uuid,
    pub item_id: Uuid,
    pub quantity: i32,
}

#[derive(InputObject, Debug, Clone)]
pub struct AdjustInventoryQuantityInput {
    pub inventory_entry_id: Uuid,
    pub quantity: i32,
}

/// Testable core of `InventoryMutation::add_item_to_inventory`. Requires
/// Editor/Owner on the ACTOR (not the item). Repeated adds of the same
/// item merge into the existing entry's quantity (unique `(actor_id,
/// item_id)` + `ON CONFLICT ... DO UPDATE`, research.md §2) rather than
/// creating a duplicate row.
pub async fn add_item_to_inventory_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: AddItemToInventoryInput,
) -> GraphQLResult<ActorInventoryEntry> {
    if input.quantity < 1 {
        return Err(Error::new(
            "Quantity must be at least 1 when adding an item",
        ));
    }

    require_actor_permission(
        state,
        user_id,
        is_admin,
        input.actor_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Actor(input.actor_id)).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    upsert_inventory_entry_pg(
        &mut conn,
        input.actor_id,
        input.item_id,
        input.quantity,
        user_id,
        crate::objectives::tracing::Reason::Added,
        None,
    )
    .await
    .map_err(Error::new)
}

/// The one place an inventory entry is created or topped up.
///
/// Extracted from `add_item_to_inventory_impl` so spec 031's pickup can run
/// the *same* write inside its own transaction (T043) rather than growing a
/// second, subtly different path to the same table. It takes a connection
/// rather than the pool precisely so a caller can enlist it in a transaction
/// it already owns; the permission decision stays with the caller, because
/// pickup and manual add answer "may you?" differently even though they write
/// identically.
///
/// `acting_user_id` is the person the write is attributed to: it lands in
/// `created_by` on a fresh row and in `updated_by` on every write, including
/// the top-up, so "who put this here" stays distinguishable from "who last
/// touched it".
///
/// Spec 106 US6: every arrival records where it came from (`reason`, and the
/// grant for a reward) in the same transaction as the row it adds to.
pub(crate) fn upsert_inventory_entry(
    conn: &mut PgConnection,
    actor_id: Uuid,
    item_id: Uuid,
    quantity: i32,
    acting_user_id: Uuid,
    reason: crate::objectives::tracing::Reason,
    grant_id: Option<Uuid>,
) -> Result<ActorInventoryEntry, String> {
    struct Failed(String);
    impl From<diesel::result::Error> for Failed {
        fn from(e: diesel::result::Error) -> Self {
            Failed(format!("Failed to record where the item came from: {e}"))
        }
    }
    conn.transaction(|conn| {
        let entry =
            upsert_row(conn, actor_id, item_id, quantity, acting_user_id).map_err(Failed)?;
        crate::objectives::tracing::record(
            conn,
            actor_id,
            item_id,
            quantity,
            reason,
            grant_id,
            acting_user_id,
        )?;
        Ok(entry)
    })
    .map_err(|Failed(message)| message)
}

fn upsert_row(
    conn: &mut PgConnection,
    actor_id: Uuid,
    item_id: Uuid,
    quantity: i32,
    acting_user_id: Uuid,
) -> Result<ActorInventoryEntry, String> {
    let item_name = world_items::table
        .filter(world_items::id.eq(item_id))
        .select(world_items::name)
        .first::<String>(conn)
        .map_err(|_| "Item not found".to_string())?;

    diesel::insert_into(world_actor_inventory::table)
        .values((
            world_actor_inventory::actor_id.eq(actor_id),
            world_actor_inventory::item_id.eq(item_id),
            world_actor_inventory::item_name_snapshot.eq(item_name.clone()),
            world_actor_inventory::quantity.eq(quantity),
            world_actor_inventory::created_by.eq(acting_user_id),
            world_actor_inventory::updated_by.eq(acting_user_id),
        ))
        .on_conflict((
            world_actor_inventory::actor_id,
            world_actor_inventory::item_id,
        ))
        .do_update()
        .set((
            world_actor_inventory::quantity.eq(world_actor_inventory::quantity + quantity),
            world_actor_inventory::item_name_snapshot.eq(item_name),
            world_actor_inventory::updated_at.eq(chrono::Utc::now().naive_utc()),
            // created_by is deliberately NOT touched on conflict: the row's
            // author is whoever first stocked it, not whoever topped it up.
            world_actor_inventory::updated_by.eq(acting_user_id),
        ))
        .returning(ActorInventoryEntry::as_returning())
        .get_result::<ActorInventoryEntry>(conn)
        .map_err(|e| format!("Failed to add item to inventory: {e}"))
}

/// [`upsert_inventory_entry`] through sqlx (spec 109): the row and where it
/// came from, in a transaction of their own (a savepoint inside a caller's
/// transaction, as Diesel's nested transaction was). The same statements in
/// the same order, and the same messages.
pub(crate) async fn upsert_inventory_entry_pg(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
    item_id: Uuid,
    quantity: i32,
    acting_user_id: Uuid,
    reason: crate::objectives::tracing::Reason,
    grant_id: Option<Uuid>,
) -> Result<ActorInventoryEntry, String> {
    let traced = |e: sqlx::Error| format!("Failed to record where the item came from: {e}");
    let mut tx = conn.begin().await.map_err(traced)?;

    // `upsert_row`. `created_by` is deliberately NOT touched on conflict: the
    // row's author is whoever first stocked it, not whoever topped it up.
    let item_name = sqlx::query_scalar!(
        "SELECT name FROM world_items WHERE id = $1 LIMIT 1",
        item_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| "Item not found".to_string())?;
    let entry = sqlx::query_as!(
        ActorInventoryEntry,
        "INSERT INTO world_actor_inventory
             (actor_id, item_id, item_name_snapshot, quantity, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $5)
         ON CONFLICT (actor_id, item_id) DO UPDATE SET
             quantity = world_actor_inventory.quantity + $4,
             item_name_snapshot = EXCLUDED.item_name_snapshot,
             updated_at = $6,
             updated_by = EXCLUDED.updated_by
         RETURNING id, actor_id, item_id, item_name_snapshot, quantity, created_at,
                   updated_at, created_by, updated_by, staged_id, equipped, attuned",
        actor_id,
        item_id,
        item_name,
        quantity,
        acting_user_id,
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| format!("Failed to add item to inventory: {e}"))?;

    // `objectives::tracing::record`. TODO(109): switch to area D's twin.
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_actors WHERE id = $1 LIMIT 1",
        actor_id
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(traced)?;
    let name = sqlx::query_scalar!(
        "SELECT name FROM world_items WHERE id = $1 LIMIT 1",
        item_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(traced)?
    .unwrap_or_default();
    sqlx::query!(
        "INSERT INTO world_inventory_movements
             (world_id, actor_id, item_id, item_name, quantity, reason, grant_id, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        world_id,
        actor_id,
        item_id,
        name,
        quantity,
        reason.as_db_str(),
        grant_id,
        acting_user_id,
    )
    .execute(&mut *tx)
    .await
    .map_err(traced)?;

    tx.commit().await.map_err(traced)?;
    Ok(entry)
}

/// The actor an inventory entry belongs to.
async fn actor_of_entry(state: &AppState, entry_id: Uuid) -> GraphQLResult<Uuid> {
    sqlx::query_scalar!(
        "SELECT actor_id FROM world_actor_inventory WHERE id = $1 LIMIT 1",
        entry_id
    )
    .fetch_one(&state.pg)
    .await
    .map_err(|_| Error::new("Inventory entry not found"))
}

/// Testable core of `InventoryMutation::adjust_inventory_quantity`. Sets
/// an absolute value (not a delta). A resulting quantity of 0 deletes the
/// row (FR-011) and this returns `Ok(None)`.
pub async fn adjust_inventory_quantity_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: AdjustInventoryQuantityInput,
) -> GraphQLResult<Option<ActorInventoryEntry>> {
    if input.quantity < 0 {
        return Err(Error::new("Quantity must not be negative"));
    }

    let entry_id = input.inventory_entry_id;
    let actor_id = actor_of_entry(state, entry_id).await?;

    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    // Spec 048 FR-036: spending an item the world has not adopted is refused.
    // Removing it is not spending it, so `removeInventoryEntry` still works.
    let unadopted = crate::staged_content::guard::carried_by_entry_pg(&mut conn, entry_id).await;
    if let Some(piece) = unadopted.map_err(|_| Error::new("Failed to read the entry"))? {
        return Err(piece.refusal());
    }

    let quantity = input.quantity;

    if quantity == 0 {
        sqlx::query!("DELETE FROM world_actor_inventory WHERE id = $1", entry_id)
            .execute(&mut *conn)
            .await
            .map_err(|_| Error::new("Failed to remove inventory entry"))?;
        return Ok(None);
    }

    let updated = sqlx::query_as!(
        ActorInventoryEntry,
        "UPDATE world_actor_inventory SET quantity = $2, updated_at = $3, updated_by = $4
         WHERE id = $1
         RETURNING id, actor_id, item_id, item_name_snapshot, quantity, created_at,
                   updated_at, created_by, updated_by, staged_id, equipped, attuned",
        entry_id,
        quantity,
        chrono::Utc::now().naive_utc(),
        user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to adjust inventory quantity: {e}")))?;

    Ok(Some(updated))
}

/// Testable core of `InventoryMutation::remove_inventory_entry`. Deletes
/// the row outright, regardless of quantity.
pub async fn remove_inventory_entry_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    inventory_entry_id: Uuid,
) -> GraphQLResult<bool> {
    let actor_id = actor_of_entry(state, inventory_entry_id).await?;

    require_actor_permission(
        state,
        user_id,
        is_admin,
        actor_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Actor(actor_id)).await?;

    sqlx::query!(
        "DELETE FROM world_actor_inventory WHERE id = $1",
        inventory_entry_id
    )
    .execute(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to remove inventory entry"))?;

    Ok(true)
}

#[derive(Default)]
pub struct InventoryMutation;

#[async_graphql::Object]
impl InventoryMutation {
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn add_item_to_inventory(
        &self,
        ctx: &Context<'_>,
        input: AddItemToInventoryInput,
    ) -> GraphQLResult<GraphQLInventoryEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        add_item_to_inventory_impl(state, auth_user.user_id, auth_user.is_admin, input)
            .await
            .map(GraphQLInventoryEntry::from)
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn adjust_inventory_quantity(
        &self,
        ctx: &Context<'_>,
        input: AdjustInventoryQuantityInput,
    ) -> GraphQLResult<Option<GraphQLInventoryEntry>> {
        // Zero removes the entry: an assistant removes through
        // `removeInventoryEntry`, under its own scope.
        if input.quantity == 0 && ctx.data_opt::<crate::mcp::grant::McpCall>().is_some() {
            return Err(Error::new(
                "Set at least 1; to remove the entry, use removeInventoryEntry.",
            ));
        }
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let result = crate::staged_content::report::on_refusal(
            ctx,
            state,
            auth_user.user_id,
            "adjustInventoryQuantity",
            adjust_inventory_quantity_impl(state, auth_user.user_id, auth_user.is_admin, input)
                .await,
        )
        .await?;
        Ok(result.map(GraphQLInventoryEntry::from))
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn remove_inventory_entry(
        &self,
        ctx: &Context<'_>,
        inventory_entry_id: Uuid,
    ) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        remove_inventory_entry_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            inventory_entry_id,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::mutations_actors::{CreateActorInput, create_actor_impl};
    use crate::graphql::mutations_items::{CreateItemInput, create_item_impl};
    use crate::test_support::pg::{
        insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    /// SC-002: repeated adds of the same item merge into a single entry's
    /// quantity, never a duplicate row.
    #[tokio::test]
    async fn adding_same_item_twice_merges_quantity() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        insert_test_scene(&mut db, world_id, owner_id);

        let item = create_item_impl(
            &state,
            owner_id,
            false,
            CreateItemInput {
                world_id,
                name: "Potion of Healing".to_string(),
                description: None,
            },
        )
        .await
        .expect("DM should create item");

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            CreateActorInput {
                world_id,
                label: "Bo Jangles".to_string(),
                is_npc: true,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await
        .expect("DM should create actor");

        add_item_to_inventory_impl(
            &state,
            owner_id,
            false,
            AddItemToInventoryInput {
                actor_id: actor.id,
                item_id: item.id,
                quantity: 3,
            },
        )
        .await
        .expect("first add should succeed");

        let entry = add_item_to_inventory_impl(
            &state,
            owner_id,
            false,
            AddItemToInventoryInput {
                actor_id: actor.id,
                item_id: item.id,
                quantity: 2,
            },
        )
        .await
        .expect("second add should merge");

        assert_eq!(
            entry.quantity, 5,
            "quantities must merge rather than duplicate rows"
        );
    }

    /// FR-011: reducing quantity to 0 removes the entry.
    #[tokio::test]
    async fn adjusting_quantity_to_zero_removes_entry() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        insert_test_scene(&mut db, world_id, owner_id);

        let item = create_item_impl(
            &state,
            owner_id,
            false,
            CreateItemInput {
                world_id,
                name: "Longsword".to_string(),
                description: None,
            },
        )
        .await
        .expect("DM should create item");

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            CreateActorInput {
                world_id,
                label: "Bo Jangles".to_string(),
                is_npc: true,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await
        .expect("DM should create actor");

        let entry = add_item_to_inventory_impl(
            &state,
            owner_id,
            false,
            AddItemToInventoryInput {
                actor_id: actor.id,
                item_id: item.id,
                quantity: 1,
            },
        )
        .await
        .expect("add should succeed");

        let result = adjust_inventory_quantity_impl(
            &state,
            owner_id,
            false,
            AdjustInventoryQuantityInput {
                inventory_entry_id: entry.id,
                quantity: 0,
            },
        )
        .await
        .expect("adjust to 0 should succeed");
        assert!(result.is_none(), "reducing to 0 must remove the entry");
    }

    /// FR-013/Assumptions: inventory permission follows the ACTOR's
    /// ownership block, not the item's — a Viewer-only-on-the-item caller
    /// with Editor on the Actor can still add it.
    #[tokio::test]
    async fn inventory_permission_follows_actor_not_item() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        insert_test_scene(&mut db, world_id, owner_id);
        let player_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, player_id, "Player");

        let item = create_item_impl(
            &state,
            owner_id,
            false,
            CreateItemInput {
                world_id,
                name: "Potion of Healing".to_string(),
                description: None,
            },
        )
        .await
        .expect("DM should create item");

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            CreateActorInput {
                world_id,
                label: "Player Character".to_string(),
                is_npc: false,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await
        .expect("DM should create actor");

        crate::graphql::mutations_actor_permissions::set_actor_permission_impl(
            &state,
            owner_id,
            false,
            crate::graphql::mutations_actor_permissions::SetActorPermissionInput {
                actor_id: actor.id,
                user_id: player_id,
                level: ActorPermissionLevel::Editor,
            },
        )
        .await
        .expect("DM should grant Editor on the actor");

        // player_id has only default Viewer on the item, but Editor on the actor.
        let entry = add_item_to_inventory_impl(
            &state,
            player_id,
            false,
            AddItemToInventoryInput {
                actor_id: actor.id,
                item_id: item.id,
                quantity: 1,
            },
        )
        .await
        .expect("Editor-on-actor caller should be able to add an item they can only view");
        assert_eq!(entry.quantity, 1);
    }

    /// Spec 018 (Genie house system) User Story 5, T054: proves the
    /// existing spec 013 items/inventory system needs ZERO Genie-specific
    /// changes. Exercises a Genie "Wish-Granted Item" — content from
    /// `packs/systems/genie/seed-content/items.json`'s "Lamp of Minor
    /// Binding" entry — through the real `createItem` / `addItemEffect` /
    /// `addItemToInventory` / `actorInventory` mutation and query stack,
    /// including a formula that uses the real `thunderforge-dice` grammar
    /// confirmed by US1 (`x=6` exploding, not an illustrative `!6`).
    #[tokio::test]
    async fn genie_wish_granted_item_round_trips_through_inventory() {
        use crate::graphql::mutations_items::{
            CreateItemInput, ItemEffectInput, add_item_effect_impl, create_item_impl,
        };
        use crate::graphql::types::{ItemEffectTrigger, ItemEffectType};

        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        insert_test_scene(&mut db, world_id, owner_id);

        let item = create_item_impl(
            &state,
            owner_id,
            false,
            CreateItemInput {
                world_id,
                name: "Lamp of Minor Binding".to_string(),
                description: Some("A dented brass lamp still warm from its last wish.".to_string()),
            },
        )
        .await
        .expect("DM should be able to create the Genie item");

        let attack_effect = add_item_effect_impl(
            &state,
            owner_id,
            false,
            item.id,
            ItemEffectInput {
                effect_type: ItemEffectType::AttackRoll,
                formula: "1d20 + CUNNING".to_string(),
                target: "Binding Attempt".to_string(),
                trigger_kind: Some(ItemEffectTrigger::OnUse),
                sort_order: Some(0),
            },
        )
        .await
        .expect("Genie attack-roll effect formula should be accepted unmodified");
        assert_eq!(attack_effect.formula, "1d20 + CUNNING");

        let damage_effect = add_item_effect_impl(
            &state,
            owner_id,
            false,
            item.id,
            ItemEffectInput {
                effect_type: ItemEffectType::Damage,
                formula: "2d6x=6".to_string(),
                target: "Bound Creature's Resolve".to_string(),
                trigger_kind: Some(ItemEffectTrigger::OnUse),
                sort_order: Some(1),
            },
        )
        .await
        .expect("Genie exploding-dice formula (x=6) should be accepted unmodified");
        assert_eq!(damage_effect.formula, "2d6x=6");

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            CreateActorInput {
                world_id,
                label: "Player Character".to_string(),
                is_npc: false,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await
        .expect("DM should create actor");

        let entry = add_item_to_inventory_impl(
            &state,
            owner_id,
            false,
            AddItemToInventoryInput {
                actor_id: actor.id,
                item_id: item.id,
                quantity: 1,
            },
        )
        .await
        .expect("adding the Genie item to inventory should succeed via the unmodified spec 013 mutation");
        assert_eq!(entry.item_name_snapshot, "Lamp of Minor Binding");
        assert_eq!(entry.quantity, 1);

        let inventory = crate::graphql::queries::inventory::actor_inventory_impl(
            &state,
            crate::auth::viewer::Viewer::caller(owner_id, false),
            actor.id,
        )
        .await
        .expect("actorInventory should return the round-tripped entry");
        assert_eq!(inventory.len(), 1);
        assert_eq!(inventory[0].item_name_snapshot, "Lamp of Minor Binding");
        assert_eq!(inventory[0].item_id, Some(item.id));
    }

    /// Constitution Principle III: every inventory write records who made
    /// it. `created_by` answers "who put this here" and must NOT move when
    /// someone else changes the row; `updated_by` answers "who last touched
    /// it" and must.
    #[tokio::test]
    async fn inventory_writes_record_created_by_and_updated_by() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        insert_test_scene(&mut db, world_id, owner_id);
        let player_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, player_id, "Player");

        let item = create_item_impl(
            &state,
            owner_id,
            false,
            CreateItemInput {
                world_id,
                name: "Rope, 50ft".to_string(),
                description: None,
            },
        )
        .await
        .expect("DM should create item");

        let actor = create_actor_impl(
            &state,
            owner_id,
            false,
            CreateActorInput {
                world_id,
                label: "Player Character".to_string(),
                is_npc: false,
                actor_type: None,
                game_system_id: None,
                description: None,
            },
        )
        .await
        .expect("DM should create actor");

        let entry = add_item_to_inventory_impl(
            &state,
            owner_id,
            false,
            AddItemToInventoryInput {
                actor_id: actor.id,
                item_id: item.id,
                quantity: 2,
            },
        )
        .await
        .expect("add should succeed");
        assert_eq!(
            entry.created_by,
            Some(owner_id),
            "a new inventory row must record its author"
        );
        assert_eq!(
            entry.updated_by,
            Some(owner_id),
            "a new inventory row's last writer is its author"
        );

        crate::graphql::mutations_actor_permissions::set_actor_permission_impl(
            &state,
            owner_id,
            false,
            crate::graphql::mutations_actor_permissions::SetActorPermissionInput {
                actor_id: actor.id,
                user_id: player_id,
                level: ActorPermissionLevel::Editor,
            },
        )
        .await
        .expect("DM should grant Editor on the actor");

        let adjusted = adjust_inventory_quantity_impl(
            &state,
            player_id,
            false,
            AdjustInventoryQuantityInput {
                inventory_entry_id: entry.id,
                quantity: 7,
            },
        )
        .await
        .expect("Editor-on-actor should adjust the quantity")
        .expect("a non-zero quantity keeps the row");
        assert_eq!(adjusted.quantity, 7);
        assert_eq!(
            adjusted.created_by,
            Some(owner_id),
            "created_by must stay with whoever first stocked the row"
        );
        assert_eq!(
            adjusted.updated_by,
            Some(player_id),
            "updated_by must name whoever last changed the row"
        );

        // A top-up through the same upsert path is an update, not a new row:
        // the author stands, the last writer moves.
        let topped_up = add_item_to_inventory_impl(
            &state,
            player_id,
            false,
            AddItemToInventoryInput {
                actor_id: actor.id,
                item_id: item.id,
                quantity: 1,
            },
        )
        .await
        .expect("Editor-on-actor should top up the entry");
        assert_eq!(topped_up.created_by, Some(owner_id));
        assert_eq!(topped_up.updated_by, Some(player_id));
    }
}
