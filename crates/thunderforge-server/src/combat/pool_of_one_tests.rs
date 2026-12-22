//! Spec 109 T043: the table's hottest mutations finish on a pool of one
//! connection.
//!
//! A request that holds its pooled connection and then asks the pool for
//! another waits on itself once every connection is held the same way: under
//! load every such request waits out the checkout timeout and comes back
//! "Failed to get DB connection". On a pool of one that wait is certain, so a
//! nested checkout fails here rather than at a busy table.
//!
//! Each test arranges its rows through the fixtures' own connections and then
//! runs the code under test on a state whose pool holds exactly one.

use uuid::Uuid;

use crate::combat::fixtures::SYSTEMS_DIR;
use crate::combat::fixtures::pg::{rng, table};
use crate::combat::hit_points::HitPointChangeKind;
use crate::graphql::actor_conditions::{Change, change_condition_impl};
use crate::graphql::mutations_attacks::set_combat_auto_apply_impl;
use crate::graphql::mutations_combat::{
    AddCombatantInput, StartCombatInput, UpdateCombatantInput, add_combatant_impl,
    advance_turn_impl, end_combat_impl, remove_combatant_impl, start_combat_impl,
    update_combatant_impl,
};
use crate::graphql::mutations_combat_hit_points::change_hit_points_impl;
use crate::graphql::mutations_combat_lair::add_lair_combatant_impl;
use crate::graphql::mutations_roll_check::roll_check_impl;
use crate::state::AppState;
use crate::test_support::pg::test_db;
use crate::test_support::{pool_of_one, test_app_state};
use thunderforge_canvas_core::roll_facets::Advantage;

/// The test state on a pool of one connection, reading the real packs.
fn state_on_one_connection() -> AppState {
    let mut state = test_app_state();
    state.pg = pool_of_one();
    state.directories.systems_dir = SYSTEMS_DIR.to_string();
    state
}

/// The Game Master's combat tracker, start to finish: every step checks the
/// GM on the connection it already holds.
#[tokio::test]
async fn the_combat_tracker_runs_on_a_pool_of_one_connection() {
    let state = state_on_one_connection();
    let t = table(&mut test_db());

    let combat = start_combat_impl(
        &state,
        t.gm,
        false,
        StartCombatInput {
            world_id: t.world_id,
            scene_id: Some(t.scene_id),
        },
    )
    .await
    .expect("start combat on a pool of one");
    let combat_id = combat.id;

    let mut added = None;
    for (label, token, actor) in [
        ("Aria", t.aria, t.aria_actor),
        ("Ogre", t.ogre, t.ogre_actor),
    ] {
        let combat = add_combatant_impl(
            &state,
            t.gm,
            false,
            AddCombatantInput {
                combat_id,
                label: label.to_string(),
                actor_id: Some(actor),
                token_id: Some(token),
                initiative: Some(10),
                tiebreak: None,
                is_npc: None,
            },
        )
        .await
        .expect("add a combatant on a pool of one");
        added = combat.combatants.last().map(|c| c.id);
    }
    let ogre: Uuid = added.expect("the ogre is in the fight");

    update_combatant_impl(
        &state,
        t.gm,
        false,
        UpdateCombatantInput {
            combatant_id: ogre,
            initiative: Some(12),
            tiebreak: None,
            active: None,
            label: None,
        },
    )
    .await
    .expect("update a combatant on a pool of one");

    add_lair_combatant_impl(&state, t.gm, false, combat_id, "The Lair".to_string())
        .await
        .expect("add the lair on a pool of one");

    set_combat_auto_apply_impl(&state, t.gm, false, combat_id, Some(true))
        .await
        .expect("set auto-apply for the encounter on a pool of one");

    advance_turn_impl(&state, t.gm, false, combat_id)
        .await
        .expect("advance the turn on a pool of one");

    remove_combatant_impl(&state, t.gm, false, ogre)
        .await
        .expect("remove a combatant on a pool of one");

    end_combat_impl(&state, t.gm, false, combat_id)
        .await
        .expect("end combat on a pool of one");
}

/// Damage and healing by the Game Master, and a condition applied and
/// cleared: each checks the GM on the connection it already holds.
#[tokio::test]
async fn hit_points_and_conditions_change_on_a_pool_of_one_connection() {
    let state = state_on_one_connection();
    let t = table(&mut test_db());

    change_hit_points_impl(&state, t.gm, false, t.ogre, HitPointChangeKind::Damage, 3)
        .await
        .expect("damage on a pool of one");
    change_hit_points_impl(&state, t.gm, false, t.ogre, HitPointChangeKind::Healing, 1)
        .await
        .expect("healing on a pool of one");

    change_condition_impl(
        &state,
        t.gm,
        false,
        t.ogre_actor,
        "prone".to_string(),
        Change::Apply(None),
    )
    .await
    .expect("apply a condition on a pool of one");
    change_condition_impl(
        &state,
        t.gm,
        false,
        t.ogre_actor,
        "prone".to_string(),
        Change::Clear,
    )
    .await
    .expect("clear a condition on a pool of one");
}

/// A check from a sheet: the permission check, the pause gate and the roll
/// each take the one connection in turn.
#[tokio::test]
async fn a_check_rolls_on_a_pool_of_one_connection() {
    use crate::graphql::mutations_roll_check::tests::{state_with_real_packs, world_with_actor};

    let mut state = state_with_real_packs();
    let (gm, world_id, actor_id) = world_with_actor(&state, "dnd5e");
    state.pg = pool_of_one();

    roll_check_impl(
        &state,
        gm,
        false,
        world_id,
        actor_id,
        "stealth".to_string(),
        Advantage::Normal,
        &mut rng(),
    )
    .await
    .expect("a check on a pool of one");
}
