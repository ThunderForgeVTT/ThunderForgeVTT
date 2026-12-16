//! `attack`, `sceneAttacks`, `pendingOffers` and `previewAttack` (spec 046
//! contracts/fight.md §1).
//!
//! Every answer is built for the caller through `types_attacks`, which asks
//! `combat::redaction` what they may know. A world member reads a world's
//! attacks; nobody else reads anything.

use async_graphql::{Context, Error, Object, Result as GraphQLResult};
use uuid::Uuid;

use crate::combat::records::AttackRecord;
use crate::graphql::types::types_attacks::{
    AttackFlag, AttackInput, GraphQLAttack, GraphQLAttackPreview, GraphQLOffer, GraphQLTurnCheck,
    Sights, build_attacks_pg, build_offers_pg,
};
use crate::graphql::{app_state, authenticated_user};

/// A page of `sceneAttacks`.
pub const SCENE_ATTACKS_PAGE: i64 = 50;

async fn member_or_refuse(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<()> {
    let actor =
        crate::auth::world_membership::actor_in_world_pg(conn, user_id, is_admin, world_id).await;
    if actor.role.is_none() && !actor.is_site_admin {
        return Err(Error::new("Not a member of this world"));
    }
    Ok(())
}

#[derive(Default)]
pub struct AttackQuery;

#[Object]
impl AttackQuery {
    /// One attack, as the caller may see it: the attacker and target read
    /// "Unknown" to a player who cannot see them (FR-002a).
    async fn attack(&self, ctx: &Context<'_>, id: Uuid) -> GraphQLResult<Option<GraphQLAttack>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (user_id, is_admin) = (user.user_id, user.is_admin);
        let systems_dir = &state.directories.systems_dir;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let Some(record) = crate::combat::records::attack_pg(&mut conn, id)
            .await
            .map_err(|_| Error::new("Failed to load attack"))?
        else {
            return Ok(None);
        };
        member_or_refuse(&mut conn, user_id, is_admin, record.world_id).await?;
        let mut sights = Sights::new(systems_dir, user_id, is_admin);
        Ok(build_attacks_pg(&mut conn, &mut sights, vec![record])
            .await
            .map_err(|e| Error::new(format!("Failed to read attack: {e}")))?
            .pop())
    }

    /// A scene's attacks, newest first, fifty at a time. `before` is the last
    /// attack of the previous page.
    async fn scene_attacks(
        &self,
        ctx: &Context<'_>,
        scene_id: Uuid,
        before: Option<Uuid>,
    ) -> GraphQLResult<Vec<GraphQLAttack>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (user_id, is_admin) = (user.user_id, user.is_admin);
        let systems_dir = &state.directories.systems_dir;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let world_id =
            sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", scene_id)
                .fetch_one(&mut *conn)
                .await
                .map_err(|_| Error::new("Scene not found"))?;
        member_or_refuse(&mut conn, user_id, is_admin, world_id).await?;

        // The page starts after `before`, when it names an attack; an id that
        // names none reads from the top, as it always has.
        let cursor = match before {
            Some(before) => sqlx::query!(
                "SELECT created_at, id FROM world_attacks WHERE id = $1",
                before
            )
            .fetch_optional(&mut *conn)
            .await
            .map_err(|_| Error::new("Failed to load attacks"))?
            .map(|row| (row.created_at, row.id)),
            None => None,
        };
        let (after_at, after_id) = cursor.unzip();
        let records = sqlx::query_as!(
            AttackRecord,
            r#"SELECT id, world_id, scene_id, combat_id, attacker_token_id, target_token_id,
                      attacker_label, target_label, ability_id, item_id, ability_name,
                      multiattack_of, to_hit_roll_id, damage_roll_id, defence, outcome,
                      distance, flags AS "flags: Vec<Option<String>>", action_cost, created_by,
                      updated_by, created_at, updated_at, attacker_kind, reroll_of
               FROM world_attacks
               WHERE scene_id = $1
                 AND ($2::timestamp IS NULL
                      OR created_at < $2 OR (created_at = $2 AND id < $3))
               ORDER BY created_at DESC, id DESC
               LIMIT $4"#,
            scene_id,
            after_at,
            after_id,
            SCENE_ATTACKS_PAGE,
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|_| Error::new("Failed to load attacks"))?;
        let mut sights = Sights::new(systems_dir, user_id, is_admin);
        build_attacks_pg(&mut conn, &mut sights, records)
            .await
            .map_err(|e| Error::new(format!("Failed to read attacks: {e}")))
    }

    /// The caller's pending offers, for a reconnect (FR-008). A Game Master
    /// receives every pending offer in the world.
    async fn pending_offers(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<GraphQLOffer>> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (user_id, is_admin) = (user.user_id, user.is_admin);
        let systems_dir = &state.directories.systems_dir;
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        member_or_refuse(&mut conn, user_id, is_admin, world_id).await?;
        let offers =
            crate::combat::offers::pending_offers_pg(&mut conn, user_id, is_admin, world_id)
                .await
                .map_err(|_| Error::new("Failed to load offers"))?;
        let mut sights = Sights::new(systems_dir, user_id, is_admin);
        build_offers_pg(&mut conn, &mut sights, offers)
            .await
            .map_err(|e| Error::new(format!("Failed to read offers: {e}")))
    }

    /// What `makeAttack` would record, and whether the turn would refuse it.
    /// A warning before rolling (FR-033): it refuses nothing and writes
    /// nothing.
    async fn preview_attack(
        &self,
        ctx: &Context<'_>,
        input: AttackInput,
    ) -> GraphQLResult<GraphQLAttackPreview> {
        let state = app_state(ctx)?;
        let user = authenticated_user(ctx)?;
        let (user_id, is_admin) = (user.user_id, user.is_admin);
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|_| Error::new("Failed to get DB connection"))?;
        let request = input.into_request()?;
        let preview = crate::combat::attack::preview_attack_pg(
            &mut conn,
            &state.directories.systems_dir,
            user_id,
            is_admin,
            &request,
        )
        .await?;
        Ok(GraphQLAttackPreview {
            distance: preview.distance,
            flags: preview
                .flags
                .iter()
                .filter_map(|f| AttackFlag::from_db_str(f))
                .collect(),
            turn: GraphQLTurnCheck {
                allowed: preview.turn.allowed,
                active_label: preview.turn.active_label,
            },
            reach: preview.reach.reach,
            range_normal: preview.reach.range_normal,
            range_long: preview.reach.range_long,
            unit: preview.unit_label,
        })
    }
}
