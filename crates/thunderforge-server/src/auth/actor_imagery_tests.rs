//! Spec 044 T071: one test per clause of B6 (contracts §5), and spec 063's
//! half of it: a holder is an Editor now, and both switches still bind them.
//!
//! Every scenario asks the gate twice: through `may_change_actor_imagery`,
//! which is what `myMayChangeImagery` reports, and through a real image
//! mutation. The two answering differently is the bug a client-side button
//! would hide, so `agrees` checks them against each other.

use super::*;
use crate::graphql::mutations_actor_claims::{
    create_and_claim_actor_impl, set_player_character_binding_impl, unclaim_actor_impl,
};
use crate::graphql::mutations_actor_images::{
    ROLE_PORTRAIT, ROLE_TOKEN, remove_actor_image_impl, upload_actor_image_impl,
};
use crate::graphql::mutations_actor_permissions::{
    SetActorPermissionInput, set_actor_permission_impl,
};
use crate::graphql::mutations_actors::{
    UpdateActorInput, set_actor_art_locked_impl, update_actor_impl,
};
use crate::graphql::mutations_worlds::{
    UpdateWorldAllowPlayerActorArtInput, update_world_allow_player_actor_art_impl,
};
use crate::test_support::pg::{
    insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::{test_app_state, tiny_png_bytes};

struct Table {
    gm: Uuid,
    world: Uuid,
    scene: Uuid,
}

fn a_table(_state: &AppState) -> Table {
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    let scene = insert_test_scene(&mut conn, world, gm);
    Table { gm, world, scene }
}

/// A player in the table's world holding a character of their own.
///
/// Bound through the players section's mutation rather than by inserting the
/// claim row. Since spec 063 a claim carries an Editor grant, and a row
/// inserted here by hand would be a holder with no grant — a state no route
/// through the product can produce, and the one in which these tests would
/// pass without proving that the switches bind an Editor.
async fn a_player_holding(state: &AppState, t: &Table, label: &str) -> (Uuid, Uuid) {
    let mut db = test_db();
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world, player, "Player");
    let member = member_id(state, t.world, player).await;
    let actor = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type, game_system_id,
             label, created_by, owned_by, is_public, is_npc, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'character', 'generic', $5, $6, $6, false, false, $7, $7)",
        crate::compendium::origin::ContentOrigin::Authored
            as crate::compendium::origin::ContentOrigin,
        actor,
        t.world,
        t.scene,
        label,
        t.gm,
        now,
    )
    .execute(&state.pg)
    .await
    .unwrap();
    set_player_character_binding_impl(state, t.gm, false, t.world, member, Some(actor))
        .await
        .expect("the Game Master binds the player to the character");
    (player, actor)
}

/// The membership row of `user` in `world`.
async fn member_id(state: &AppState, world: Uuid, user: Uuid) -> Uuid {
    sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        world,
        user,
    )
    .fetch_one(&state.pg)
    .await
    .unwrap()
}

/// A member of the table's world the Game Master has granted `level` on
/// `actor` by hand, holding no claim on it.
async fn a_hand_granted(
    state: &AppState,
    t: &Table,
    actor: Uuid,
    level: ActorPermissionLevel,
) -> Uuid {
    let user = {
        let mut db = test_db();
        let user = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, user, "Player");
        user
    };
    grant_by_hand(state, t, actor, user, level).await;
    user
}

async fn grant_by_hand(
    state: &AppState,
    t: &Table,
    actor: Uuid,
    user: Uuid,
    level: ActorPermissionLevel,
) {
    set_actor_permission_impl(
        state,
        t.gm,
        false,
        SetActorPermissionInput {
            actor_id: actor,
            user_id: user,
            level,
        },
    )
    .await
    .expect("the Game Master grants access by hand");
}

async fn rename(state: &AppState, user: Uuid, actor: Uuid, label: &str) -> bool {
    update_actor_impl(
        state,
        user,
        false,
        UpdateActorInput {
            actor_id: actor,
            label: Some(label.into()),
            is_npc: None,
            actor_type: None,
            description: None,
        },
    )
    .await
    .is_ok()
}

async fn gate(state: &AppState, user: Uuid, actor: Uuid) -> Result<(), ImageryRefusal> {
    may_change_actor_imagery(state, user, false, actor)
        .await
        .expect("the gate answers")
}

/// The gate and a real image mutation give the same answer, and a refusal
/// arrives with the refusal's own words.
async fn agrees(state: &AppState, user: Uuid, actor: Uuid) -> Result<(), ImageryRefusal> {
    let expected = gate(state, user, actor).await;
    let removed = remove_actor_image_impl(state, user, false, actor, ROLE_TOKEN.into()).await;
    match expected {
        Ok(()) => assert!(removed.is_ok(), "the gate allowed what removal refused"),
        Err(refusal) => {
            let err = removed.expect_err("the gate refused what removal allowed");
            assert_eq!(err.message, refusal.message());
        }
    }
    expected
}

async fn set_world(state: &AppState, t: &Table, allow: bool) {
    update_world_allow_player_actor_art_impl(
        state,
        t.gm,
        false,
        UpdateWorldAllowPlayerActorArtInput {
            world_id: t.world,
            allow,
        },
    )
    .await
    .expect("the Game Master sets the world");
}

async fn portraits_of(state: &AppState, actor: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "n!" FROM world_actor_images WHERE actor_id = $1 AND role = $2"#,
        actor,
        ROLE_PORTRAIT,
    )
    .fetch_one(&state.pg)
    .await
    .unwrap()
}

/// FR-030: the holder may, and another player in the same world may not.
#[tokio::test]
async fn a_holder_may_and_another_player_may_not() {
    let state = test_app_state();
    let t = a_table(&state);
    let (holder, actor) = a_player_holding(&state, &t, "Mirela").await;
    let (other, _) = a_player_holding(&state, &t, "Tobin").await;

    assert_eq!(agrees(&state, holder, actor).await, Ok(()));
    assert_eq!(
        agrees(&state, other, actor).await,
        Err(ImageryRefusal::NotHolder)
    );

    upload_actor_image_impl(
        &state,
        holder,
        false,
        actor,
        ROLE_PORTRAIT.into(),
        tiny_png_bytes(),
        None,
    )
    .await
    .expect("the holder uploads a portrait");
    assert_eq!(portraits_of(&state, actor).await, 1);
}

/// A player who created their own character holds it, and stops holding it
/// when the claim ends.
#[tokio::test]
async fn a_created_character_is_held_until_released() {
    let state = test_app_state();
    let t = a_table(&state);
    let player = {
        sqlx::query!(
            "UPDATE worlds SET allow_player_created_actors = true WHERE id = $1",
            t.world,
        )
        .execute(&state.pg)
        .await
        .unwrap();
        let mut db = test_db();
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, player, "Player");
        player
    };
    let claim = create_and_claim_actor_impl(&state, player, t.world, "Wren".into(), None)
        .await
        .expect("the player creates a character");
    let actor = claim.actor_id;

    assert_eq!(agrees(&state, player, actor).await, Ok(()));

    unclaim_actor_impl(&state, t.gm, false, actor, None)
        .await
        .expect("the Game Master releases the character");
    assert_eq!(
        agrees(&state, player, actor).await,
        Err(ImageryRefusal::NotHolder)
    );
}

/// Spec 063 User Story 2, scenario 1: a claim hands over the sheet and not
/// the Game Master's say over the look.
///
/// This test used to assert the opposite of its first half — that a holder
/// may not rename the character — which was ADR-105 Decision 2 and is what
/// ADR-110 supersedes. What it guarded is still guarded, from the other
/// side: then the look was the one thing a holder could change, now it is
/// the one thing a lock can still keep from them.
#[tokio::test]
async fn a_lock_holds_against_a_holder_who_may_edit_the_sheet() {
    let state = test_app_state();
    let t = a_table(&state);
    let (holder, actor) = a_player_holding(&state, &t, "Mirela").await;

    set_actor_art_locked_impl(&state, t.gm, false, actor, true)
        .await
        .expect("the Game Master locks a look");

    assert_eq!(
        agrees(&state, holder, actor).await,
        Err(ImageryRefusal::Locked)
    );
    assert!(
        rename(&state, holder, actor, "Renamed").await,
        "the holder edits the sheet while its look is locked"
    );
}

/// Spec 063 User Story 2, scenario 4, and FR-010: neither switch binds
/// somebody the Game Master granted Editor by hand, and neither did before.
#[tokio::test]
async fn neither_switch_binds_an_editor_granted_by_hand() {
    let state = test_app_state();
    let t = a_table(&state);
    let (holder, actor) = a_player_holding(&state, &t, "Mirela").await;
    let trusted = a_hand_granted(&state, &t, actor, ActorPermissionLevel::Editor).await;

    set_world(&state, &t, false).await;
    set_actor_art_locked_impl(&state, t.gm, false, actor, true)
        .await
        .unwrap();

    assert_eq!(agrees(&state, trusted, actor).await, Ok(()));
    assert_eq!(
        agrees(&state, holder, actor).await,
        Err(ImageryRefusal::Locked)
    );
}

/// FR-008 and FR-010 together: once the Game Master sets the holder's access
/// by hand it is a hand grant, with a hand grant's standing over the look.
/// Setting it to the level the claim had already given is enough — the
/// decision is what changes hands, not the level.
#[tokio::test]
async fn a_holder_the_game_master_then_grants_by_hand_is_bound_by_neither() {
    let state = test_app_state();
    let t = a_table(&state);
    let (holder, actor) = a_player_holding(&state, &t, "Mirela").await;
    set_actor_art_locked_impl(&state, t.gm, false, actor, true)
        .await
        .unwrap();
    assert_eq!(
        agrees(&state, holder, actor).await,
        Err(ImageryRefusal::Locked)
    );

    grant_by_hand(&state, &t, actor, holder, ActorPermissionLevel::Editor).await;
    assert_eq!(agrees(&state, holder, actor).await, Ok(()));
}

/// The other order: Editor by hand first, the claim second. FR-005 leaves
/// that access exactly as it was, so the claim does not bring the switches
/// down on somebody the Game Master had already trusted.
#[tokio::test]
async fn claiming_does_not_bind_somebody_already_granted_editor_by_hand() {
    let state = test_app_state();
    let t = a_table(&state);
    let (_, actor) = a_player_holding(&state, &t, "Mirela").await;
    unclaim_actor_impl(&state, t.gm, false, actor, None)
        .await
        .expect("the Game Master releases the character");

    let trusted = a_hand_granted(&state, &t, actor, ActorPermissionLevel::Editor).await;
    let member = member_id(&state, t.world, trusted).await;
    set_player_character_binding_impl(&state, t.gm, false, t.world, member, Some(actor))
        .await
        .expect("the Game Master binds the trusted player");

    set_actor_art_locked_impl(&state, t.gm, false, actor, true)
        .await
        .unwrap();
    assert_eq!(agrees(&state, trusted, actor).await, Ok(()));
}

/// FR-030a: the world setting off refuses every holder in the world, and
/// turning it back on restores them.
#[tokio::test]
async fn the_world_setting_off_refuses_every_actor() {
    let state = test_app_state();
    let t = a_table(&state);
    let (first, a) = a_player_holding(&state, &t, "Mirela").await;
    let (second, b) = a_player_holding(&state, &t, "Tobin").await;

    set_world(&state, &t, false).await;
    assert_eq!(
        agrees(&state, first, a).await,
        Err(ImageryRefusal::WorldSettingOff)
    );
    assert_eq!(
        agrees(&state, second, b).await,
        Err(ImageryRefusal::WorldSettingOff)
    );

    set_world(&state, &t, true).await;
    assert_eq!(agrees(&state, first, a).await, Ok(()));
}

/// FR-030b: a lock refuses that character only, whatever the setting.
#[tokio::test]
async fn a_lock_refuses_that_actor_only() {
    let state = test_app_state();
    let t = a_table(&state);
    let (first, a) = a_player_holding(&state, &t, "Mirela").await;
    let (second, b) = a_player_holding(&state, &t, "Tobin").await;

    let locked = set_actor_art_locked_impl(&state, t.gm, false, a, true)
        .await
        .expect("the Game Master locks a look");
    assert!(locked.art_locked);

    assert_eq!(agrees(&state, first, a).await, Err(ImageryRefusal::Locked));
    assert_eq!(agrees(&state, second, b).await, Ok(()));

    // The lock is reported even when the world setting is also off.
    set_world(&state, &t, false).await;
    assert_eq!(gate(&state, first, a).await, Err(ImageryRefusal::Locked));
}

/// FR-032: neither switch touches the Game Master, who may replace a
/// player's art; and only the Game Master may flip either switch.
#[tokio::test]
async fn the_game_master_is_refused_by_neither() {
    let state = test_app_state();
    let t = a_table(&state);
    let (holder, actor) = a_player_holding(&state, &t, "Mirela").await;

    upload_actor_image_impl(
        &state,
        holder,
        false,
        actor,
        ROLE_PORTRAIT.into(),
        tiny_png_bytes(),
        None,
    )
    .await
    .expect("the holder uploads a portrait");

    set_world(&state, &t, false).await;
    set_actor_art_locked_impl(&state, t.gm, false, actor, true)
        .await
        .unwrap();
    assert_eq!(agrees(&state, t.gm, actor).await, Ok(()));
    upload_actor_image_impl(
        &state,
        t.gm,
        false,
        actor,
        ROLE_PORTRAIT.into(),
        tiny_png_bytes(),
        None,
    )
    .await
    .expect("the Game Master replaces the player's portrait");
    assert_eq!(portraits_of(&state, actor).await, 1, "replaced, not added");

    assert!(
        set_actor_art_locked_impl(&state, holder, false, actor, false)
            .await
            .is_err(),
        "a player may not unlock their own look"
    );
    assert!(
        update_world_allow_player_actor_art_impl(
            &state,
            holder,
            false,
            UpdateWorldAllowPlayerActorArtInput {
                world_id: t.world,
                allow: true,
            },
        )
        .await
        .is_err(),
        "a player may not turn the world setting back on"
    );
}

/// SC-010: a refused player is told which rule stopped them.
#[test]
fn the_three_refusals_say_different_things() {
    let all = [
        ImageryRefusal::NotHolder,
        ImageryRefusal::WorldSettingOff,
        ImageryRefusal::Locked,
    ];
    let messages: std::collections::HashSet<_> = all.iter().map(|r| r.message()).collect();
    let reasons: std::collections::HashSet<_> = all.iter().map(|r| r.reason()).collect();
    assert_eq!(messages.len(), 3);
    assert_eq!(reasons.len(), 3);
}
