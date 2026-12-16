//! Abilities an item carries, and the binding facet that decides which may.
//!
//! Spec 033 FR-018 to FR-020. The item peer of `mutations_actor_abilities`,
//! following its shape deliberately — attach, detach, list, tombstones — so
//! that "an ability is attached to a thing" has one behaviour rather than two.
//!
//! # The refusal
//!
//! A type declares exactly one subject: a character, an item, or nothing
//! (FR-018 as clarified). FR-019 requires that refusal at the data boundary
//! rather than only in the interface, and SC-011 measures it "including
//! attempts that bypass the interface" — so it lives here, in the mutation,
//! not in a disabled button.

use async_graphql::{Context, Error, InputObject, Object, Result as GraphQLResult, SimpleObject};
use uuid::Uuid;

use crate::ability_vocabulary::{Binds, for_system};
use crate::auth::world_membership::{is_dm_of_world, require_world_member_pg};
use crate::compendium::origin::ContentOrigin;
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::WorldAbility;
use crate::play_pause::gate::refuse_world_if_paused;

/// One ability an item carries, as a sheet needs it.
#[derive(SimpleObject, Debug, Clone)]
pub struct GraphQLItemAbilityEntry {
    pub id: Uuid,
    /// `null` once the ability itself is deleted — the row survives as a
    /// tombstone so the item does not silently lose a line.
    pub ability_id: Option<Uuid>,
    pub ability_name: String,
    /// The stored type identity, or `null` for a tombstone.
    pub classification: Option<String>,
    pub grade: Option<i32>,
}

#[derive(InputObject, Debug, Clone)]
pub struct AttachAbilityToItemInput {
    pub item_id: Uuid,
    pub ability_id: Uuid,
}

/// The world an item belongs to, and the ability's own world.
///
/// Both, because an ability may only be attached to an item in the same world
/// — attaching across worlds would make one world's content reachable from
/// another, which FR-039 forbids outright.
async fn worlds_of(
    conn: &mut sqlx::PgConnection,
    item_id: Uuid,
    ability_id: Uuid,
) -> Result<(Uuid, WorldAbility), sqlx::Error> {
    let item_world: Uuid = sqlx::query_scalar!(
        "SELECT world_id FROM world_items WHERE id = $1 LIMIT 1",
        item_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let ability = sqlx::query_as!(
        WorldAbility,
        r#"SELECT id, world_id, name, description, classification, grade, gm_only,
                  created_by, updated_by, created_at, updated_at, reach, range_normal,
                  range_long, needs_line_of_sight, action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<Uuid>>",
                  origin AS "origin: ContentOrigin"
           FROM world_abilities
           WHERE id = $1
           LIMIT 1"#,
        ability_id
    )
    .fetch_one(&mut *conn)
    .await?;

    Ok((item_world, ability))
}

/// A pooled connection, with the message every resolver here gave when the
/// pool had none to hand.
async fn connection(state: &AppState) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

/// Testable core of `attachAbilityToItem`.
pub async fn attach_ability_to_item_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    input: AttachAbilityToItemInput,
) -> GraphQLResult<GraphQLItemAbilityEntry> {
    let item_id = input.item_id;
    let ability_id = input.ability_id;

    let (world_id, ability) = {
        let mut conn = connection(state).await?;
        worlds_of(&mut conn, item_id, ability_id)
            .await
            .map_err(|_| Error::new("Item or ability not found"))?
    };

    if ability.world_id != world_id {
        return Err(Error::new(
            "An ability can only be attached to an item in its own world",
        ));
    }

    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the DM (Owner or GM) may attach abilities to items",
        ));
    }
    refuse_world_if_paused(state, world_id).await?;

    // FR-019: the binding facet decides, server-side. A type that binds to a
    // character is refused here even when the caller skipped the interface
    // entirely, which is what SC-011 measures.
    let systems_dir = state.directories.systems_dir.clone();
    let classification = ability.classification.clone();
    let mut conn = connection(state).await?;

    let binds = {
        let wanted = classification.clone();
        let system_id: Option<String> = sqlx::query_scalar!(
            "SELECT game_system_id FROM worlds WHERE id = $1 LIMIT 1",
            world_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to read this world's system"))?;
        let vocabulary = for_system(
            &systems_dir,
            system_id.as_deref(),
            std::slice::from_ref(&wanted),
        );
        vocabulary.get(&wanted).map(|kind| kind.binds)
    };

    match binds {
        Some(Binds::Item) => {}
        // An unrecognised type has no declared binding in this world. Refused
        // rather than allowed: attaching content the active system cannot
        // describe is the one case where "leave it alone" is the safe answer.
        _ => {
            return Err(Error::new(format!(
                "Abilities of type \"{classification}\" do not attach to items in this world"
            )));
        }
    }

    let snapshot = ability.name.clone();
    let grade = ability.grade;

    // A conflict inserts nothing and so returns no row, which is the
    // refusal below.
    let inserted = sqlx::query_scalar!(
        "INSERT INTO world_item_abilities
             (item_id, ability_id, ability_name_snapshot, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $4)
         ON CONFLICT (item_id, ability_id) DO NOTHING
         RETURNING id",
        item_id,
        ability_id,
        snapshot,
        user_id,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("This item already carries that ability"))?;

    Ok(GraphQLItemAbilityEntry {
        id: inserted,
        ability_id: Some(ability_id),
        ability_name: ability.name,
        classification: Some(ability.classification),
        grade,
    })
}

/// Every ability an item carries, for the item's own sheet (FR-020).
pub async fn item_abilities_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    item_id: Uuid,
) -> GraphQLResult<Vec<GraphQLItemAbilityEntry>> {
    let mut conn = connection(state).await?;

    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_items WHERE id = $1 LIMIT 1",
        item_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Item not found"))?;

    async {
        require_world_member_pg(&mut conn, user_id, world_id)
            .await
            .map_err(|_| sqlx::Error::RowNotFound)?;
        let _ = is_admin;

        let rows = sqlx::query!(
            r#"SELECT ia.id AS "id!", ia.ability_id, ia.ability_name_snapshot AS "ability_name_snapshot!",
                      a.classification AS "classification?", a.grade AS "grade?"
               FROM world_item_abilities ia
               LEFT JOIN world_abilities a ON a.id = ia.ability_id
               WHERE ia.item_id = $1"#,
            item_id
        )
        .fetch_all(&mut *conn)
        .await?;

        Ok::<_, sqlx::Error>(
            rows.into_iter()
                .map(|row| GraphQLItemAbilityEntry {
                    id: row.id,
                    ability_id: row.ability_id,
                    ability_name: row.ability_name_snapshot,
                    classification: row.classification,
                    grade: row.grade,
                })
                .collect(),
        )
    }
    .await
    .map_err(|_| Error::new("Failed to read this item's abilities"))
}

use crate::state::AppState;

#[derive(Default)]
pub struct ItemAbilityMutation;

#[Object]
impl ItemAbilityMutation {
    /// Attach an ability to an item, if its type binds to items (FR-019).
    #[graphql(directive = mcp::apply("items:write".to_owned(), Some("item".to_owned())))]
    async fn attach_ability_to_item(
        &self,
        ctx: &Context<'_>,
        input: AttachAbilityToItemInput,
    ) -> GraphQLResult<GraphQLItemAbilityEntry> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        attach_ability_to_item_impl(state, auth_user.user_id, auth_user.is_admin, input).await
    }
}

#[derive(Default)]
pub struct ItemAbilityQuery;

#[Object]
impl ItemAbilityQuery {
    /// The abilities this item carries.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn item_abilities(
        &self,
        ctx: &Context<'_>,
        item_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLItemAbilityEntry>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        item_abilities_impl(state, auth_user.user_id, auth_user.is_admin, item_id).await
    }
}

#[cfg(test)]
#[path = "mutations_item_abilities_tests.rs"]
mod tests;
