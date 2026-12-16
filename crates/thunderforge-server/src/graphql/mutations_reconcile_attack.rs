//! Spec 046 research R16: an attack queued while disconnected, parsed and
//! resolved at replay. Split from `mutations_reconcile` (spec 109) to keep
//! that file within the length limit; the rules are unchanged.

use serde::Deserialize;
use sqlx::PgConnection;
use thunderforge_cache_core::conflict::Role;
use uuid::Uuid;

use super::{GraphQLReconcileOutcome, GraphQLRejectionReason, QueuedChangeInput};
use crate::state::AppState;
use crate::world::twins::token_control;

/// An attack queued while disconnected (spec 046 research R16).
///
/// `{"type": "make_attack", "token": {"id": <attacker>}, "attack": {…}}`: the
/// attacker where a move keeps its token, so a client matches the outcome to
/// its subject the same way. Nothing in it is a result — the server rolls.
#[derive(Debug, Deserialize)]
struct AttackIntentCommand {
    #[serde(rename = "type")]
    kind: String,
    token: AttackIntentToken,
    attack: AttackIntentBody,
}

#[derive(Debug, Deserialize)]
struct AttackIntentToken {
    id: Uuid,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AttackIntentBody {
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
    target_token_id: Option<Uuid>,
    targets: Option<Vec<Uuid>>,
    /// `"REACTION"` and the rest, as GraphQL spells them.
    action_cost: Option<String>,
}

pub(super) fn parse_attack_intent(
    command: &serde_json::Value,
) -> Option<crate::combat::attack::AttackRequest> {
    use crate::combat::attack::{ActionCost, AttackRequest};
    let parsed: AttackIntentCommand = serde_json::from_value(command.clone()).ok()?;
    if parsed.kind != thunderforge_cache_core::queue::ATTACK_INTENT_TYPE {
        return None;
    }
    let action_cost = match parsed.attack.action_cost.as_deref() {
        None => None,
        Some(spelled) => Some(match spelled.to_ascii_uppercase().as_str() {
            "ACTION" => ActionCost::Action,
            "BONUS_ACTION" => ActionCost::BonusAction,
            "REACTION" => ActionCost::Reaction,
            "LEGENDARY" => ActionCost::Legendary,
            "FREE" => ActionCost::Free,
            _ => return None,
        }),
    };
    Some(AttackRequest {
        attacker: crate::combat::attack::Attacker::Token(parsed.token.id),
        ability_id: parsed.attack.ability_id,
        item_id: parsed.attack.item_id,
        target_token_id: parsed.attack.target_token_id,
        targets: parsed.attack.targets,
        action_cost,
        bindings: Vec::new(),
        // A queued attack carries no choice (spec 084): it is rolled plainly.
        advantage: Default::default(),
    })
}

/// Resolve a queued attack at replay, always answering with an outcome.
///
/// Made as the person who queued it (a Game Master may relay a player's, as
/// with any change; a player may relay nobody's), against the combat the
/// server holds now. A turn refusal is `NOT_YOUR_TURN` with the sentence a
/// live attack is refused with, and — because `make_attack` refuses before
/// its transaction opens — nothing is rolled, recorded or spent.
///
/// Spec 109: `combat::attack::make_attack` is area D's and still Diesel (it
/// opens its own transaction across the roll, the record and the spend), so
/// the attack itself runs on a Diesel connection of its own, as it ran
/// before. TODO(109): switch to area D's twin when it lands (T031).
#[allow(clippy::too_many_arguments)]
pub(super) async fn apply_attack_intent(
    state: &AppState,
    conn: &mut PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    user_id: Uuid,
    role: Role,
    change: QueuedChangeInput,
    intent: crate::combat::attack::AttackRequest,
) -> GraphQLReconcileOutcome {
    use crate::combat::attack::FightRefusal;
    let local_id = change.local_id;
    let subject_user = change.attributed_to_user_id.unwrap_or(user_id);
    if subject_user != user_id && !matches!(role, Role::GameMaster) {
        return GraphQLReconcileOutcome::rejected(
            local_id,
            GraphQLRejectionReason::PermissionDenied,
        );
    }
    // The attacker must be in the world this batch is for. A queued attack is
    // always a creature's: a lair's action is a Game Master's, made live.
    let crate::combat::attack::Attacker::Token(attacker_token_id) = intent.attacker else {
        return GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::Invalid);
    };
    match token_control(conn, attacker_token_id).await {
        Ok(Some(control)) if control.world_id == world_id => {}
        Ok(_) => {
            return GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::GoneAway);
        }
        Err(_) => {
            return GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::Invalid);
        }
    }
    let Ok(mut attack_conn) = state.db_pool.get() else {
        return GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::Invalid);
    };
    let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::from_rng(&mut rand::rng());
    let is_admin = false;
    match crate::combat::attack::make_attack(
        &mut attack_conn,
        systems_dir,
        subject_user,
        is_admin,
        &intent,
        &mut rng,
    ) {
        Ok(_) => GraphQLReconcileOutcome::accepted(local_id),
        Err(FightRefusal::NotYourTurn(sentence)) => {
            GraphQLReconcileOutcome::not_your_turn(local_id, sentence)
        }
        // Spec 048 FR-036: a piece the world has not adopted is not this
        // player's to use, whenever the intent was made.
        Err(FightRefusal::NotControlled) | Err(FightRefusal::NotAdopted(_)) => {
            GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::PermissionDenied)
        }
        Err(FightRefusal::Paused(_)) => {
            GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::PlayPaused)
        }
        Err(FightRefusal::NotFound(_)) => {
            GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::GoneAway)
        }
        Err(FightRefusal::Invalid(_)) | Err(FightRefusal::Failed(_)) => {
            GraphQLReconcileOutcome::rejected(local_id, GraphQLRejectionReason::Invalid)
        }
    }
}
