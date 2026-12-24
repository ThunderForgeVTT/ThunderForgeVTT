//! Spec 013: Item creation, field-editing, deletion, and effect CRUD
//! (`createItem`, `updateItem`, `deleteItem`, `addItemEffect`,
//! `updateItemEffect`, `removeItemEffect`). See contracts/graphql-items.md.

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use uuid::Uuid;

use crate::auth::item_permissions::require_item_permission;
use crate::auth::world_membership::is_dm_of_world;
use crate::compendium::origin::ContentOrigin;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::graphql::types::{
    ActorPermissionLevel, GraphQLItem, GraphQLItemEffect, ItemEffectTrigger, ItemEffectType,
};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::{ItemEffect, WorldItem};
use crate::play_pause::gate::refuse_world_if_paused;
use crate::state::AppState;

#[derive(InputObject, Debug, Clone)]
pub struct CreateItemInput {
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct UpdateItemInput {
    pub item_id: Uuid,
    pub name: Option<String>,
    pub description: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct ItemEffectInput {
    pub effect_type: ItemEffectType,
    pub formula: String,
    pub target: String,
    pub trigger_kind: Option<ItemEffectTrigger>,
    pub sort_order: Option<i32>,
}

/// FR-006: a minimal structural check — not a ruleset-aware evaluator
/// (data-model.md `world_item_effects`). Rejects empty/whitespace-only
/// formulas and formulas with no alphanumeric content at all; anything
/// past that (dice notation, bare stat words, `+`/`-` combinations) is
/// accepted as-authored since this spec never resolves the formula.
fn validate_formula(formula: &str) -> GraphQLResult<()> {
    // Held to the length rolling holds it to, so a saved formula can always
    // be rolled; only the length, the rest is as authored.
    thunderforge_dice::check_formula_length(formula).map_err(|e| Error::new(e.to_string()))?;
    let trimmed = formula.trim();
    if trimmed.is_empty() {
        return Err(Error::new("Effect formula must not be empty"));
    }
    if !trimmed.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err(Error::new(
            "Effect formula must contain at least one letter or digit (e.g. \"3d6\", \"STAT\")",
        ));
    }
    Ok(())
}

fn validate_target(target: &str) -> GraphQLResult<()> {
    if target.trim().is_empty() {
        return Err(Error::new("Effect target must not be empty"));
    }
    Ok(())
}

/// Testable core of `ItemMutation::create_item`. DM-only (FR-002);
/// `description`/icon are optional (Clarifications); no name-uniqueness
/// check is performed (FR-019).
pub async fn create_item_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: CreateItemInput,
) -> GraphQLResult<WorldItem> {
    if !is_dm_of_world(state, user_id, is_admin, input.world_id).await? {
        return Err(Error::new("Only the DM (Owner or GM) may create items"));
    }
    refuse_world_if_paused(state, input.world_id).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let item = sqlx::query_as!(
        WorldItem,
        r#"INSERT INTO world_items
               (weight, origin, world_id, name, description, icon_asset_id, created_by)
           VALUES (NULL, $1, $2, $3, $4, NULL, $5)
           RETURNING id, world_id, name, description, icon_asset_id, created_by, created_at,
                     updated_at, reach, range_normal, range_long, needs_line_of_sight,
                     action_cost, legendary_cost,
                     multiattack AS "multiattack: Vec<Option<Uuid>>",
                     properties AS "properties: Vec<Option<String>>",
                     origin AS "origin: ContentOrigin", weight"#,
        // Made here, by a person: authored (spec 048 FR-033a).
        ContentOrigin::Authored as ContentOrigin,
        input.world_id,
        input.name,
        input.description,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to create item: {e}")))?;
    // Spec 105 (T062): a description's `[[links]]`, as its writer sees.
    if let Some(text) = item.description.as_deref() {
        crate::markdown::links::save_links_pg(
            &mut conn,
            item.world_id,
            crate::markdown::links::LinkSource::Item(item.id),
            text,
            crate::auth::viewer::Viewer::caller(user_id, is_admin),
        )
        .await
        .map_err(|e| Error::new(format!("Failed to save the description's links: {e}")))?;
    }
    Ok(item)
}

/// Testable core of `ItemMutation::update_item`. Requires Editor or Owner.
pub async fn update_item_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: UpdateItemInput,
) -> GraphQLResult<WorldItem> {
    require_item_permission(
        state,
        user_id,
        is_admin,
        input.item_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Item(input.item_id)).await?;

    let item_id = input.item_id;
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let name = input.name.clone();
    let description = input.description.clone();

    let existing = sqlx::query!(
        "SELECT world_id, name, description FROM world_items WHERE id = $1 LIMIT 1",
        item_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Item not found"))?;

    // Spec 105 (T062): a description's `[[links]]`, as its writer sees.
    if let Some(text) = description.as_deref() {
        crate::markdown::links::save_links_pg(
            &mut conn,
            existing.world_id,
            crate::markdown::links::LinkSource::Item(item_id),
            text,
            crate::auth::viewer::Viewer::caller(user_id, is_admin),
        )
        .await
        .map_err(|e| Error::new(format!("Failed to save the description's links: {e}")))?;
    }
    sqlx::query_as!(
        WorldItem,
        r#"UPDATE world_items SET name = $2, description = $3, updated_at = $4
           WHERE id = $1
           RETURNING id, world_id, name, description, icon_asset_id, created_by, created_at,
                     updated_at, reach, range_normal, range_long, needs_line_of_sight,
                     action_cost, legendary_cost,
                     multiattack AS "multiattack: Vec<Option<Uuid>>",
                     properties AS "properties: Vec<Option<String>>",
                     origin AS "origin: ContentOrigin", weight"#,
        item_id,
        name.unwrap_or(existing.name),
        description.or(existing.description),
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to update item: {e}")))
}

/// Testable core of `ItemMutation::delete_item`. Requires Owner (FR-018).
/// Never blocked by outstanding lore links or inventory references
/// (FR-017) — those FKs are `ON DELETE SET NULL`, not `RESTRICT`.
pub async fn delete_item_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    item_id: Uuid,
) -> GraphQLResult<bool> {
    require_item_permission(
        state,
        user_id,
        is_admin,
        item_id,
        ActorPermissionLevel::Owner,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Item(item_id)).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    sqlx::query!("DELETE FROM world_items WHERE id = $1", item_id)
        .execute(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to delete item"))?;

    Ok(true)
}

/// Testable core of `ItemMutation::add_item_effect`. Requires Editor or
/// Owner on the parent item (FR-005).
pub async fn add_item_effect_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    item_id: Uuid,
    effect: ItemEffectInput,
) -> GraphQLResult<ItemEffect> {
    require_item_permission(
        state,
        user_id,
        is_admin,
        item_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Item(item_id)).await?;
    validate_formula(&effect.formula)?;
    validate_target(&effect.target)?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    sqlx::query_as!(
        ItemEffect,
        "INSERT INTO world_item_effects
             (item_id, effect_type, formula, target, trigger_kind, sort_order)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, item_id, effect_type, formula, target, trigger_kind, sort_order,
                   created_at, updated_at",
        item_id,
        effect.effect_type.as_db_str(),
        effect.formula,
        effect.target,
        effect.trigger_kind.map(|t| t.as_db_str().to_string()),
        effect.sort_order.unwrap_or(0),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to add item effect: {e}")))
}

/// The item an effect belongs to.
async fn parent_item_of(state: &AppState, effect_id: Uuid) -> GraphQLResult<Uuid> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    sqlx::query_scalar!(
        "SELECT item_id FROM world_item_effects WHERE id = $1 LIMIT 1",
        effect_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Item effect not found"))
}

/// Testable core of `ItemMutation::update_item_effect`. Requires Editor or
/// Owner on the parent item.
pub async fn update_item_effect_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    effect_id: Uuid,
    effect: ItemEffectInput,
) -> GraphQLResult<ItemEffect> {
    validate_formula(&effect.formula)?;
    validate_target(&effect.target)?;

    let parent_item_id = parent_item_of(state, effect_id).await?;

    require_item_permission(
        state,
        user_id,
        is_admin,
        parent_item_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Item(parent_item_id)).await?;

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let existing_sort_order = sqlx::query_scalar!(
        "SELECT sort_order FROM world_item_effects WHERE id = $1 LIMIT 1",
        effect_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Item effect not found"))?;

    sqlx::query_as!(
        ItemEffect,
        "UPDATE world_item_effects
         SET effect_type = $2, formula = $3, target = $4, trigger_kind = $5,
             sort_order = $6, updated_at = $7
         WHERE id = $1
         RETURNING id, item_id, effect_type, formula, target, trigger_kind, sort_order,
                   created_at, updated_at",
        effect_id,
        effect.effect_type.as_db_str(),
        effect.formula,
        effect.target,
        effect.trigger_kind.map(|t| t.as_db_str().to_string()),
        effect.sort_order.unwrap_or(existing_sort_order),
        chrono::Utc::now().naive_utc(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to update item effect: {e}")))
}

/// Testable core of `ItemMutation::remove_item_effect`. Requires Editor or
/// Owner on the parent item.
pub async fn remove_item_effect_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    effect_id: Uuid,
) -> GraphQLResult<bool> {
    let parent_item_id = parent_item_of(state, effect_id).await?;

    require_item_permission(
        state,
        user_id,
        is_admin,
        parent_item_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    refuse_content_if_paused(state, PausableContent::Item(parent_item_id)).await?;

    sqlx::query!("DELETE FROM world_item_effects WHERE id = $1", effect_id)
        .execute(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to remove item effect"))?;

    Ok(true)
}

/// Loads an item's effects, ordered for display (`sort_order`).
async fn load_item_effects(state: &AppState, item_id: Uuid) -> GraphQLResult<Vec<ItemEffect>> {
    sqlx::query_as!(
        ItemEffect,
        "SELECT id, item_id, effect_type, formula, target, trigger_kind, sort_order,
                created_at, updated_at
         FROM world_item_effects WHERE item_id = $1 ORDER BY sort_order ASC",
        item_id
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load item effects"))
}

async fn to_graphql_item(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    row: WorldItem,
) -> GraphQLResult<GraphQLItem> {
    let effects = load_item_effects(state, row.id).await?;
    let my_permission_level =
        crate::auth::item_permissions::effective_item_permission(state, user_id, is_admin, row.id)
            .await?;
    Ok(GraphQLItem::from_row(row, effects, my_permission_level))
}

#[derive(Default)]
pub struct ItemMutation;

#[async_graphql::Object]
impl ItemMutation {
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn create_item(
        &self,
        ctx: &Context<'_>,
        input: CreateItemInput,
    ) -> GraphQLResult<GraphQLItem> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let row = create_item_impl(state, auth_user.user_id, auth_user.is_admin, input).await?;
        to_graphql_item(state, auth_user.user_id, auth_user.is_admin, row).await
    }

    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn update_item(
        &self,
        ctx: &Context<'_>,
        input: UpdateItemInput,
    ) -> GraphQLResult<GraphQLItem> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let row = update_item_impl(state, auth_user.user_id, auth_user.is_admin, input).await?;
        to_graphql_item(state, auth_user.user_id, auth_user.is_admin, row).await
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn delete_item(&self, ctx: &Context<'_>, item_id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        delete_item_impl(state, auth_user.user_id, auth_user.is_admin, item_id).await
    }

    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn add_item_effect(
        &self,
        ctx: &Context<'_>,
        item_id: Uuid,
        effect: ItemEffectInput,
    ) -> GraphQLResult<GraphQLItemEffect> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        add_item_effect_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            item_id,
            effect,
        )
        .await
        .map(GraphQLItemEffect::from)
    }

    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn update_item_effect(
        &self,
        ctx: &Context<'_>,
        effect_id: Uuid,
        effect: ItemEffectInput,
    ) -> GraphQLResult<GraphQLItemEffect> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        update_item_effect_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            effect_id,
            effect,
        )
        .await
        .map(GraphQLItemEffect::from)
    }

    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn remove_item_effect(&self, ctx: &Context<'_>, effect_id: Uuid) -> GraphQLResult<bool> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        remove_item_effect_impl(state, auth_user.user_id, auth_user.is_admin, effect_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{
        insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    /// FR-002: only the DM may create an item.
    #[tokio::test]
    async fn only_dm_can_create_item() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let player_id = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, player_id, "Player");

        let denied = create_item_impl(
            &state,
            player_id,
            false,
            CreateItemInput {
                world_id,
                name: "Should not exist".to_string(),
                description: None,
            },
        )
        .await;
        assert!(
            denied.is_err(),
            "a non-DM caller must not be able to create an item"
        );

        let created = create_item_impl(
            &state,
            owner_id,
            false,
            CreateItemInput {
                world_id,
                name: "Potion of Healing".to_string(),
                description: Some("Restores hit points".to_string()),
            },
        )
        .await
        .expect("DM should be able to create an item");
        assert_eq!(created.name, "Potion of Healing");
        assert!(
            created.icon_asset_id.is_none(),
            "icon is optional (Clarifications)"
        );
    }

    /// FR-019: two items may share the same name in the same world.
    #[tokio::test]
    async fn item_names_may_collide() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        for _ in 0..2 {
            create_item_impl(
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
            .expect("duplicate names must be allowed");
        }
    }

    /// FR-006: an empty formula is rejected before any write.
    #[tokio::test]
    async fn add_item_effect_rejects_empty_formula() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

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

        let result = add_item_effect_impl(
            &state,
            owner_id,
            false,
            item.id,
            ItemEffectInput {
                effect_type: ItemEffectType::Damage,
                formula: "   ".to_string(),
                target: "Hit Points".to_string(),
                trigger_kind: None,
                sort_order: None,
            },
        )
        .await;
        assert!(result.is_err(), "an empty formula must be rejected");
    }

    /// FR-005: an item can carry more than one effect, added independently.
    #[tokio::test]
    async fn item_can_carry_multiple_effects() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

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

        add_item_effect_impl(
            &state,
            owner_id,
            false,
            item.id,
            ItemEffectInput {
                effect_type: ItemEffectType::AttackRoll,
                formula: "1d20 + STAT + MODIFIERS".to_string(),
                target: "Attack Roll".to_string(),
                trigger_kind: None,
                sort_order: Some(0),
            },
        )
        .await
        .expect("attack-roll effect should be added");

        add_item_effect_impl(
            &state,
            owner_id,
            false,
            item.id,
            ItemEffectInput {
                effect_type: ItemEffectType::Damage,
                formula: "2d8".to_string(),
                target: "Hit Points".to_string(),
                trigger_kind: None,
                sort_order: Some(1),
            },
        )
        .await
        .expect("damage effect should be added");

        let effects = load_item_effects(&state, item.id)
            .await
            .expect("should load effects");
        assert_eq!(effects.len(), 2);
    }

    /// Spec 013 (T042, US3, FR-017): deleting an item is never blocked by
    /// an outstanding lore in-text link to it, and the referencing
    /// `world_lore_links` row's `target_item_id` is nulled (via the
    /// migration's `ON DELETE SET NULL`) rather than the row being
    /// removed — the existing broken-link render path (spec 012) treats
    /// a null-FK'd row as unresolved with no new code path required.
    #[tokio::test]
    async fn deleting_an_item_nulls_referencing_lore_links_instead_of_blocking() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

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

        let mut conn = crate::test_support::own_connection().await.unwrap();
        let now = chrono::Utc::now().naive_utc();
        let lore_entry_id = uuid::Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_lore_entries
                 (id, world_id, title, slug, content, created_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
            lore_entry_id,
            world_id,
            "Alchemist's Notes",
            "alchemists-notes",
            "See [[Potion of Healing]].",
            owner_id,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("failed to insert test lore entry");

        let link_id = uuid::Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_lore_links
                 (id, source_lore_entry_id, raw_title, target_kind, target_item_id)
             VALUES ($1, $2, $3, $4, $5)",
            link_id,
            lore_entry_id,
            "Potion of Healing",
            "item",
            item.id,
        )
        .execute(&mut *conn)
        .await
        .expect("failed to insert test lore link");

        delete_item_impl(&state, owner_id, false, item.id)
            .await
            .expect("delete must not be blocked by the outstanding lore link");

        let target_item_id: Option<uuid::Uuid> = sqlx::query_scalar!(
            "SELECT target_item_id FROM world_lore_links WHERE id = $1",
            link_id
        )
        .fetch_one(&mut *conn)
        .await
        .expect("lore link row must still exist");
        assert_eq!(
            target_item_id, None,
            "target_item_id must be nulled by ON DELETE SET NULL, not left dangling"
        );

        // The source entry itself is untouched — only the link's target FK
        // was nulled, per data-model.md's ON DELETE SET NULL rationale.
        sqlx::query_scalar!(
            "SELECT id FROM world_lore_entries WHERE id = $1",
            lore_entry_id
        )
        .fetch_one(&mut *conn)
        .await
        .expect("source lore entry must be unaffected");
    }
}

#[cfg(test)]
#[path = "mutations_items_formula_tests.rs"]
mod formula_tests;
