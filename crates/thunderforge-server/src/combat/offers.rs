//! An offer of damage or healing, taken or declined once (spec 046 US2,
//! decision 1, FR-005, FR-008, FR-009).
//!
//! Nobody is told by the software that they have been hit. A hit arrives at
//! whoever controls the target as an offer; they take it and their hit points
//! change, or they decline it and nothing does. An offer waits: it survives
//! its controller going offline and is there when they come back, and it never
//! expires or resolves itself. A Game Master may take or decline it for them at
//! any time, and the table is told that the Game Master did.
//!
//! # C6: once
//!
//! The offer row is locked (`SELECT … FOR UPDATE`) and its status read under
//! the lock, so two people pressing Take together resolve it once: the second
//! waits for the first to commit, then finds it resolved and is refused.
//!
//! # Offers and relinking
//!
//! An offer is bound to its token **and to the token's link state when the
//! offer was made** (`world_offers.target_linked`). A goblin copy hit for 5
//! and then relinked to its NPC would otherwise land those 5 on the NPC's own
//! sheet — every future copy's starting hit points — though the attack was
//! rolled against a goblin with its own. So taking an offer whose token has
//! been relinked or unlinked since is **refused**, with a sentence saying so;
//! declining it still works, and the Game Master changes hit points by hand if
//! the hit should stand. The token row is locked before the comparison, as
//! damage to a copy locks it, so a relink cannot slip between the check and
//! the write.

use uuid::Uuid;

use crate::combat::attack::FightRefusal;
use crate::combat::hit_points::HitPointChangeKind;
use crate::combat::records::*;
use crate::world_events::EVENT_CODE_OFFER_CHANGED;

/// C6's sentence.
pub const ALREADY_RESOLVED: &str = "That offer has already been resolved";

/// A condition offered to a marker with no sheet.
pub const NO_ACTOR: &str = "That creature has no sheet to hold a condition";

/// The relink rule's sentence.
pub const RELINKED_SINCE: &str = "That creature was relinked after this offer was made, so its hit points are a different record now. Decline the offer, and change its hit points by hand if the hit should stand.";

async fn offer_for_update_pg(
    conn: &mut sqlx::PgConnection,
    offer_id: Uuid,
) -> Result<OfferRecord, sqlx::Error> {
    sqlx::query_as!(
        OfferRecord,
        "SELECT id, world_id, scene_id, attack_id, target_token_id, target_linked, kind, amount,
                status, resolved_by, resolved_on_behalf, resolved_at, created_by, updated_by,
                created_at, updated_at, rolled_amount, parts, save_id, effect_id,
                condition_id, level
         FROM world_offers WHERE id = $1 LIMIT 1 FOR UPDATE",
        offer_id,
    )
    .fetch_one(&mut *conn)
    .await
}

/// Take or decline an offer.
///
/// By a controller of the offer's token (research R7), or by a Game Master,
/// who resolves it on its controller's behalf when a player controls it.
/// Taking applies the change through `apply_hit_point_change` in the same
/// transaction as the offer's new status, so the two commit together or not
/// at all.
pub async fn resolve_offer_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    offer_id: Uuid,
    take: bool,
) -> Result<OfferRecord, FightRefusal> {
    use crate::combat::controllers::{may_move_pg, player_controllers_pg, token_control_pg};
    use sqlx::Connection as _;

    let not_there = || FightRefusal::NotFound("That offer is not there".to_string());
    let world_id = sqlx::query_scalar!(
        "SELECT world_id FROM world_offers WHERE id = $1 LIMIT 1",
        offer_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(not_there)?;

    // C10.
    crate::play_pause::gate::refuse_if_paused_pg(&mut *conn, world_id)
        .await
        .map_err(FightRefusal::Paused)?;

    let mut tx = conn.begin().await?;
    let offer = offer_for_update_pg(&mut tx, offer_id).await?;

    let control = token_control_pg(&mut tx, offer.target_token_id)
        .await?
        .ok_or_else(not_there)?;
    let runs_the_world =
        crate::auth::world_membership::actor_in_world_pg(&mut tx, user_id, is_admin, world_id)
            .await
            .runs_the_world();
    let players = player_controllers_pg(&mut tx, &control).await?;
    // A token no player controls is the Game Masters' to resolve.
    if !runs_the_world && !may_move_pg(&mut tx, user_id, is_admin, &control).await? {
        return Err(FightRefusal::NotControlled);
    }
    // C6: decided under the lock.
    if offer.status != OFFER_PENDING {
        return Err(FightRefusal::Invalid(ALREADY_RESOLVED.to_string()));
    }
    let on_behalf = runs_the_world && !players.is_empty() && !players.contains(&user_id);

    let status = if take {
        // The token row, locked before it is compared, as damage to a copy
        // locks it (research R5): a relink waits here, or this waits for it.
        let linked_now = sqlx::query_scalar!(
            "SELECT linked FROM tokens WHERE token_id = $1 LIMIT 1 FOR UPDATE",
            offer.target_token_id
        )
        .fetch_one(&mut *tx)
        .await?;
        if linked_now != offer.target_linked && is_hit_points(&offer.kind) {
            return Err(FightRefusal::Invalid(RELINKED_SINCE.to_string()));
        }
        apply_offer_pg(&mut tx, systems_dir, &offer, user_id).await?;
        OFFER_TAKEN
    } else {
        OFFER_DECLINED
    };

    let now = chrono::Utc::now().naive_utc();
    let updated = sqlx::query_as!(
        OfferRecord,
        "UPDATE world_offers
         SET status = $2, resolved_by = $3, resolved_on_behalf = $4, resolved_at = $5,
             updated_by = $3, updated_at = $5
         WHERE id = $1
         RETURNING id, world_id, scene_id, attack_id, target_token_id, target_linked, kind,
                   amount, status, resolved_by, resolved_on_behalf, resolved_at, created_by,
                   updated_by, created_at, updated_at, rolled_amount, parts, save_id, effect_id,
                   condition_id, level",
        offer_id,
        status,
        user_id,
        on_behalf,
        now,
    )
    .fetch_one(&mut *tx)
    .await?;

    let _ = crate::world_events::record_world_event_pg(
        &mut tx,
        world_id,
        EVENT_CODE_OFFER_CHANGED,
        Some(serde_json::json!({ "offerId": offer_id })),
        user_id,
    )
    .await;
    tx.commit().await?;
    crate::rules::metrics::offer(&updated.kind, status);
    Ok(updated)
}

fn is_hit_points(kind: &str) -> bool {
    kind == OFFER_DAMAGE || kind == OFFER_HEALING
}

/// What taking an offer does, in the caller's transaction (spec 046 and
/// 126): damage or healing changes hit points (and damage tests a
/// concentrating creature, R9); a condition is put on the creature, keyed to
/// the effect it came from; a condition's ending lifts that effect's hold;
/// an effect's ending ends it.
pub async fn apply_offer_pg(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    offer: &OfferRecord,
    user_id: Uuid,
) -> Result<(), FightRefusal> {
    match offer.kind.as_str() {
        OFFER_DAMAGE | OFFER_HEALING => {
            let kind = if offer.kind == OFFER_HEALING {
                HitPointChangeKind::Healing
            } else {
                HitPointChangeKind::Damage
            };
            crate::combat::hit_points::apply_hit_point_change_pg(
                &mut *conn,
                systems_dir,
                offer.target_token_id,
                kind,
                offer.amount,
                user_id,
            )
            .await
            .map_err(FightRefusal::Invalid)?;
            if offer.kind == OFFER_DAMAGE {
                // The same RNG `rollDice` uses (ADR-044).
                let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::from_rng(&mut rand::rng());
                // Boxed: a concentration save settles through offers too.
                Box::pin(crate::combat::effects::after_damage_pg(
                    &mut *conn,
                    systems_dir,
                    offer.target_token_id,
                    offer.amount,
                    user_id,
                    &mut rng,
                ))
                .await?;
            }
        }
        OFFER_CONDITION => {
            let Some(actor) = sqlx::query_scalar!(
                "SELECT actor_id FROM tokens WHERE token_id = $1",
                offer.target_token_id
            )
            .fetch_optional(&mut *conn)
            .await?
            .flatten() else {
                return Err(FightRefusal::Invalid(NO_ACTOR.to_string()));
            };
            let condition = offer.condition_id.as_deref().unwrap_or_default();
            let source = offer
                .effect_id
                .map(|e| e.to_string())
                .unwrap_or_else(|| "manual".to_string());
            crate::actor_conditions::apply_from_pg(
                &mut *conn,
                systems_dir,
                actor,
                condition,
                user_id,
                offer.level.and_then(|l| u8::try_from(l).ok()),
                &source,
            )
            .await?;
            crate::actor_conditions::announce_changed_pg(
                &mut *conn,
                offer.world_id,
                actor,
                user_id,
            )
            .await;
            crate::combat::effects::after_condition_pg(&mut *conn, systems_dir, actor, user_id)
                .await?;
        }
        OFFER_CONDITION_END => {
            let Some(actor) = sqlx::query_scalar!(
                "SELECT actor_id FROM tokens WHERE token_id = $1",
                offer.target_token_id
            )
            .fetch_optional(&mut *conn)
            .await?
            .flatten() else {
                return Ok(());
            };
            let source = offer
                .effect_id
                .map(|e| e.to_string())
                .unwrap_or_else(|| "manual".to_string());
            sqlx::query!(
                "DELETE FROM world_actor_conditions
                 WHERE actor_id = $1 AND condition_id = $2 AND source_key = $3",
                actor,
                offer.condition_id.as_deref().unwrap_or_default(),
                source,
            )
            .execute(&mut *conn)
            .await?;
            crate::actor_conditions::announce_changed_pg(
                &mut *conn,
                offer.world_id,
                actor,
                user_id,
            )
            .await;
        }
        OFFER_EFFECT_END => {
            let Some(effect) = offer.effect_id else {
                return Ok(());
            };
            let reason = offer
                .parts
                .as_ref()
                .and_then(|p| p.get("reason"))
                .and_then(|r| r.as_str())
                .unwrap_or(crate::combat::effects::ENDED_CONCENTRATION_LOST)
                .to_string();
            match crate::combat::effects::end_effect_pg(&mut *conn, effect, &reason, user_id).await
            {
                // Ended some other way meanwhile: taking it changes nothing.
                Ok(_) | Err(FightRefusal::Invalid(_)) => {}
                Err(other) => return Err(other),
            }
        }
        _ => {}
    }
    Ok(())
}

/// Whether `user_id` may resolve this offer: a controller of its token, or a
/// Game Master of its world.
pub async fn may_resolve_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    offer: &OfferRecord,
) -> Result<bool, sqlx::Error> {
    if crate::auth::world_membership::actor_in_world_pg(
        &mut *conn,
        user_id,
        is_admin,
        offer.world_id,
    )
    .await
    .runs_the_world()
    {
        return Ok(true);
    }
    match crate::combat::controllers::token_control_pg(&mut *conn, offer.target_token_id).await? {
        Some(control) => {
            crate::combat::controllers::may_move_pg(conn, user_id, is_admin, &control).await
        }
        None => Ok(false),
    }
}

/// The pending offers `user_id` may resolve, oldest first (FR-008).
///
/// A Game Master receives every pending offer in the world, since they may
/// resolve any of them (FR-009). A player receives only those against a
/// creature they control — never one against somebody else's, which would
/// tell them what was hit.
pub async fn pending_offers_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> Result<Vec<OfferRecord>, sqlx::Error> {
    let pending = sqlx::query_as!(
        OfferRecord,
        "SELECT id, world_id, scene_id, attack_id, target_token_id, target_linked, kind, amount,
                status, resolved_by, resolved_on_behalf, resolved_at, created_by, updated_by,
                created_at, updated_at, rolled_amount, parts, save_id, effect_id,
                condition_id, level
         FROM world_offers WHERE world_id = $1 AND status = $2
         ORDER BY created_at, id",
        world_id,
        OFFER_PENDING,
    )
    .fetch_all(&mut *conn)
    .await?;
    let runs_the_world =
        crate::auth::world_membership::actor_in_world_pg(&mut *conn, user_id, is_admin, world_id)
            .await
            .runs_the_world();
    if runs_the_world {
        return Ok(pending);
    }
    let mut mine = Vec::new();
    let mut decided: std::collections::HashMap<Uuid, bool> = std::collections::HashMap::new();
    for offer in pending {
        let controls = match decided.get(&offer.target_token_id) {
            Some(answer) => *answer,
            None => {
                let answer = may_resolve_pg(&mut *conn, user_id, is_admin, &offer).await?;
                decided.insert(offer.target_token_id, answer);
                answer
            }
        };
        if controls {
            mine.push(offer);
        }
    }
    Ok(mine)
}

#[cfg(test)]
#[path = "offers_tests.rs"]
mod tests;
