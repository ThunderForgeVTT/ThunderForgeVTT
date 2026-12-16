//! Queued moves and attacks against a running combat (spec 046), split from
//! `mutations_reconcile_tests` (spec 109) to keep each file within the length
//! limit.

use super::tests::{move_command, token_x};
use super::*;

/// Spec 046 C1: a move queued offline meets the turn at replay, against the
/// combat the server holds then. Refused with the same sentence a live move
/// gets, and nothing written. A token not in the fight is not held, the
/// player is not held on their own turn, and the Game Master never is.
#[tokio::test]
async fn a_queued_move_on_somebody_elses_turn_is_refused_and_says_whose() {
    let state = crate::test_support::test_app_state();
    // Area D's fight fixture and turn setter are still Diesel (spec 109).
    let mut dconn = state.db_pool.get().unwrap();
    let fight = crate::combat::turn::tests::fight(&mut dconn);
    let mut conn = state.pg.acquire().await.unwrap();

    let refused = apply_one(
        &mut conn,
        crate::combat::fixtures::SYSTEMS_DIR,
        fight.world_id,
        fight.player,
        Role::Player,
        take_reconnect_seq(fight.world_id),
        move_command(fight.hero, 7.0),
    )
    .await;
    assert!(!refused.applied);
    assert_eq!(refused.reason, Some(GraphQLRejectionReason::NotYourTurn));
    assert_eq!(refused.refusal.as_deref(), Some("It is Ogre's turn"));
    assert_eq!(
        token_x(&mut conn, fight.hero).await,
        0.0,
        "nothing was applied"
    );

    let exploring = apply_one(
        &mut conn,
        crate::combat::fixtures::SYSTEMS_DIR,
        fight.world_id,
        fight.player,
        Role::Player,
        take_reconnect_seq(fight.world_id),
        move_command(fight.bystander, 4.0),
    )
    .await;
    assert!(exploring.applied, "{:?}", exploring.reason);

    crate::combat::turn::tests::set_turn(&mut dconn, fight.combat_id, fight.hero_combatant);
    let on_turn = apply_one(
        &mut conn,
        crate::combat::fixtures::SYSTEMS_DIR,
        fight.world_id,
        fight.player,
        Role::Player,
        take_reconnect_seq(fight.world_id),
        move_command(fight.hero, 7.0),
    )
    .await;
    assert!(on_turn.applied, "{:?}", on_turn.reason);

    crate::combat::turn::tests::set_turn(&mut dconn, fight.combat_id, fight.ogre_combatant);
    let gm = apply_one(
        &mut conn,
        crate::combat::fixtures::SYSTEMS_DIR,
        fight.world_id,
        fight.gm,
        Role::GameMaster,
        take_reconnect_seq(fight.world_id),
        move_command(fight.hero, 9.0),
    )
    .await;
    assert!(gm.applied, "a Game Master is never held: {:?}", gm.reason);
}

/// Spec 046 US5: a move replayed at reconnect spends movement as a live one
/// does, by the drag rule (a queued move carries no route): three squares is
/// fifteen feet, against the creature that moved, whoever replays it.
#[tokio::test]
async fn a_replayed_move_spends_movement_by_the_drag_rule() {
    let state = crate::test_support::test_app_state();
    // Area D's fight fixture and turn setter are still Diesel (spec 109).
    let mut dconn = state.db_pool.get().unwrap();
    let fight = crate::combat::turn::tests::fight(&mut dconn);
    let mut conn = state.pg.acquire().await.unwrap();
    sqlx::query!(
        "UPDATE worlds SET game_system_id = 'dnd5e' WHERE id = $1",
        fight.world_id
    )
    .execute(&mut *conn)
    .await
    .expect("a 5e world");
    async fn spent(conn: &mut PgConnection, combatant: Uuid) -> f64 {
        sqlx::query_scalar!(
            "SELECT movement_spent FROM world_combatant_budgets WHERE combatant_id = $1 LIMIT 1",
            combatant
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap_or(0.0)
    }

    crate::combat::turn::tests::set_turn(&mut dconn, fight.combat_id, fight.hero_combatant);
    let moved = apply_one(
        &mut conn,
        crate::combat::fixtures::SYSTEMS_DIR,
        fight.world_id,
        fight.player,
        Role::Player,
        take_reconnect_seq(fight.world_id),
        move_command(fight.hero, 15.0),
    )
    .await;
    assert!(moved.applied, "{:?}", moved.reason);
    assert_eq!(spent(&mut conn, fight.hero_combatant).await, 15.0);

    let gm = apply_one(
        &mut conn,
        crate::combat::fixtures::SYSTEMS_DIR,
        fight.world_id,
        fight.gm,
        Role::GameMaster,
        take_reconnect_seq(fight.world_id),
        move_command(fight.ogre, 10.0),
    )
    .await;
    assert!(gm.applied, "{:?}", gm.reason);
    assert_eq!(
        spent(&mut conn, fight.ogre_combatant).await,
        10.0,
        "a Game Master moving the ogre spends the ogre's movement"
    );
    assert_eq!(spent(&mut conn, fight.hero_combatant).await, 15.0);
}

/// Spec 046 T057 (research R16): an attack queued offline is resolved at
/// replay by the same rules as a live one. On somebody else's turn it is
/// refused with the live sentence and nothing is rolled, recorded or offered;
/// on the attacker's own turn it is made.
#[tokio::test]
async fn a_queued_attack_is_resolved_at_replay_and_refused_off_turn_spending_nothing() {
    use crate::combat::fixtures::*;
    let state = crate::test_support::test_app_state();
    // Area D's fixtures are still Diesel (spec 109).
    let mut dconn = state.db_pool.get().unwrap();
    let t = table(&mut dconn);
    // The party has met these two, so sight is the only thing judged here.
    show_npcs(&mut dconn, &t);
    let combat = fight(
        &mut dconn,
        &t,
        &[(t.aria, "Aria"), (t.ogre, "Ogre")],
        t.ogre,
    );
    let mut conn = state.pg.acquire().await.unwrap();

    let queued = |local: &str| QueuedChangeInput {
        local_id: local.to_string(),
        command: async_graphql::Json(serde_json::json!({
            "type": thunderforge_cache_core::queue::ATTACK_INTENT_TYPE,
            "token": { "id": t.aria },
            "attack": { "abilityId": t.longsword, "targetTokenId": t.goblin },
        })),
        attributed_to_user_id: None,
        reported_outcome: None,
    };
    let intent = parse_attack_intent(&queued("x").command.0).expect("an attack intent");
    assert_eq!(
        intent.attacker,
        crate::combat::attack::Attacker::Token(t.aria)
    );
    assert!(
        parse_token_edit(&queued("x").command.0).is_none(),
        "not a token edit"
    );

    let refused = apply_attack_intent(
        &state,
        &mut conn,
        SYSTEMS_DIR,
        t.world_id,
        t.player,
        Role::Player,
        queued("off-turn"),
        intent.clone(),
    )
    .await;
    assert!(!refused.applied);
    assert_eq!(refused.reason, Some(GraphQLRejectionReason::NotYourTurn));
    assert_eq!(refused.refusal.as_deref(), Some("It is Ogre's turn"));
    assert_eq!(attacks_in(&mut dconn, t.scene_id), 0, "nothing recorded");
    assert_eq!(offers_in(&mut dconn, t.world_id), 0, "nothing offered");
    let rolls = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM world_roll_records WHERE world_id = $1"#,
        t.world_id
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(rolls, 0, "nothing rolled");

    // Aria's turn: the same intent is made.
    let aria_combatant = sqlx::query_scalar!(
        "SELECT id FROM world_combatants WHERE combat_id = $1 AND token_id = $2 LIMIT 1",
        combat,
        t.aria,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    crate::combat::turn::tests::set_turn(&mut dconn, combat, aria_combatant);
    let made = apply_attack_intent(
        &state,
        &mut conn,
        SYSTEMS_DIR,
        t.world_id,
        t.player,
        Role::Player,
        queued("on-turn"),
        intent,
    )
    .await;
    assert!(made.applied, "{:?}", made.reason);
    assert_eq!(attacks_in(&mut dconn, t.scene_id), 1);
    assert_eq!(offers_in(&mut dconn, t.world_id), 1);
}
