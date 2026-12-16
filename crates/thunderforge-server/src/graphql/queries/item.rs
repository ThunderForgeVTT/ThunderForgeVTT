//! Spec 013: Item catalog queries (`worldItems`, `item`, `suggestItemName`).
//! See contracts/graphql-items.md.

use async_graphql::Context;

use crate::compendium::origin::ContentOrigin;
use crate::graphql::types::GraphQLItem;
use crate::graphql::*;
use crate::mcp::directive::mcp;
use crate::models::{ItemEffect, WorldItem};
use crate::state::AppState;

async fn load_item_effects(
    state: &AppState,
    item_id: uuid::Uuid,
) -> GraphQLResult<Vec<ItemEffect>> {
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
    user_id: uuid::Uuid,
    is_admin: bool,
    row: WorldItem,
) -> GraphQLResult<GraphQLItem> {
    let effects = load_item_effects(state, row.id).await?;
    let my_permission_level =
        crate::auth::item_permissions::effective_item_permission(state, user_id, is_admin, row.id)
            .await?;
    Ok(GraphQLItem::from_row(row, effects, my_permission_level))
}

/// Testable core of `ItemQuery::world_items`. Every world member sees
/// every item at at least Viewer level by default (FR-008); `search`
/// filters `name`/`description` case-insensitively, matching the NPC
/// catalog's existing search behavior.
pub async fn world_items_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    world_id: uuid::Uuid,
    search: Option<String>,
) -> GraphQLResult<Vec<WorldItem>> {
    require_visible_world(state, user_id, is_admin, world_id).await?;

    // An absent or blank search lists everything.
    let pattern = search
        .as_ref()
        .filter(|s| !s.trim().is_empty())
        .map(|term| format!("%{}%", term.replace('%', "\\%").replace('_', "\\_")));
    let rows = sqlx::query_as!(
        WorldItem,
        r#"SELECT id, world_id, name, description, icon_asset_id, created_by, created_at,
                  updated_at, reach, range_normal, range_long, needs_line_of_sight,
                  action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<uuid::Uuid>>",
                  properties AS "properties: Vec<Option<String>>",
                  origin AS "origin: ContentOrigin", weight
           FROM world_items
           WHERE world_id = $1
             AND ($2::text IS NULL OR name ILIKE $2 OR description ILIKE $2)
           ORDER BY name ASC"#,
        world_id,
        pattern,
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load world items"))?;

    // Spec 015: excluded from list queries entirely when disabled.
    crate::moderation::filter_visible(state, "world_item", rows, |i| i.id).await
}

/// Testable core of `ItemQuery::item`. Denies access to anyone without at
/// least Viewer access under the item's ownership block (FR-018) —
/// enforced here by requiring at least world visibility, then letting the
/// caller's `myPermissionLevel` on the response reflect their real level
/// (every world member defaults to Viewer, per FR-008/FR-003).
pub async fn item_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    item_id: uuid::Uuid,
) -> GraphQLResult<WorldItem> {
    let row = sqlx::query_as!(
        WorldItem,
        r#"SELECT id, world_id, name, description, icon_asset_id, created_by, created_at,
                  updated_at, reach, range_normal, range_long, needs_line_of_sight,
                  action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<uuid::Uuid>>",
                  properties AS "properties: Vec<Option<String>>",
                  origin AS "origin: ContentOrigin", weight
           FROM world_items WHERE id = $1 LIMIT 1"#,
        item_id
    )
    .fetch_optional(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to load item"))?
    .ok_or_else(|| Error::new("Item not found"))?;

    require_visible_world(state, user_id, is_admin, row.world_id).await?;

    Ok(row)
}

/// Testable core of `ItemQuery::suggest_item_name`. Non-blocking "did you
/// mean?" nudge (FR-020) — uses the `pg_trgm` extension's `similarity()`
/// function against the trigram GIN index on `world_items.name`
/// (research.md §3). Never gates `createItem`.
pub async fn suggest_item_name_impl(
    state: &AppState,
    user_id: uuid::Uuid,
    is_admin: bool,
    world_id: uuid::Uuid,
    name: String,
) -> GraphQLResult<Vec<WorldItem>> {
    require_visible_world(state, user_id, is_admin, world_id).await?;

    sqlx::query_as!(
        WorldItem,
        r#"SELECT id, world_id, name, description, icon_asset_id, created_by, created_at,
                  updated_at, reach, range_normal, range_long, needs_line_of_sight,
                  action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<uuid::Uuid>>",
                  properties AS "properties: Vec<Option<String>>",
                  origin AS "origin: ContentOrigin", weight
           FROM world_items
           WHERE world_id = $1 AND similarity(name, $2) > 0.4
           ORDER BY similarity(name, $2) DESC
           LIMIT 5"#,
        world_id,
        name,
    )
    .fetch_all(&state.pg)
    .await
    .map_err(|_| Error::new("Failed to search item names"))
}

#[derive(Default)]
pub struct ItemQuery;

#[async_graphql::Object]
impl ItemQuery {
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_items(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
        search: Option<String>,
    ) -> GraphQLResult<Vec<GraphQLItem>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let rows = world_items_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            search,
        )
        .await?;
        let mut result = Vec::with_capacity(rows.len());
        for row in rows {
            result.push(to_graphql_item(state, auth_user.user_id, auth_user.is_admin, row).await?);
        }
        Ok(result)
    }

    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn item(&self, ctx: &Context<'_>, item_id: uuid::Uuid) -> GraphQLResult<GraphQLItem> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let row = item_impl(state, auth_user.user_id, auth_user.is_admin, item_id).await?;

        // Spec 015: single-entity queries return a moderation placeholder
        // instead of real content, for every caller including the owner
        // (contracts/graphql-moderation.md) — never excluded like a list.
        if crate::moderation::effective_status(state, "world_item", row.id)
            .await?
            .is_some()
        {
            let my_permission_level = crate::auth::item_permissions::effective_item_permission(
                state,
                auth_user.user_id,
                auth_user.is_admin,
                row.id,
            )
            .await?;
            let case_id = crate::moderation::active_case_id(state, "world_item", row.id).await?;
            return Ok(GraphQLItem::moderated_placeholder(
                row.id,
                row.world_id,
                my_permission_level,
                case_id,
            ));
        }

        to_graphql_item(state, auth_user.user_id, auth_user.is_admin, row).await
    }

    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn suggest_item_name(
        &self,
        ctx: &Context<'_>,
        world_id: uuid::Uuid,
        name: String,
    ) -> GraphQLResult<Vec<GraphQLItem>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        let rows =
            suggest_item_name_impl(state, auth_user.user_id, auth_user.is_admin, world_id, name)
                .await?;
        let mut result = Vec::with_capacity(rows.len());
        for row in rows {
            result.push(to_graphql_item(state, auth_user.user_id, auth_user.is_admin, row).await?);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::mutations_items::{CreateItemInput, create_item_impl};
    use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
    use crate::test_support::test_app_state;

    /// FR-008: every world member sees every item at at least Viewer.
    #[tokio::test]
    async fn world_items_returns_all_items_for_a_member() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        create_item_impl(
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

        let items = world_items_impl(&state, owner_id, false, world_id, None)
            .await
            .expect("member should list items");
        assert_eq!(items.len(), 1);
    }

    /// FR-020: near-name matches surface via similarity, exact non-matches don't.
    #[tokio::test]
    async fn suggest_item_name_finds_close_matches() {
        let state = test_app_state();
        let mut db = test_db();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);

        create_item_impl(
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

        let suggestions = suggest_item_name_impl(
            &state,
            owner_id,
            false,
            world_id,
            "Potion of Healng".to_string(),
        )
        .await
        .expect("suggest query should succeed");
        assert_eq!(
            suggestions.len(),
            1,
            "a close typo should still surface the existing item"
        );

        let none = suggest_item_name_impl(
            &state,
            owner_id,
            false,
            world_id,
            "Completely Unrelated Thing".to_string(),
        )
        .await
        .expect("suggest query should succeed");
        assert!(none.is_empty());
    }
}
