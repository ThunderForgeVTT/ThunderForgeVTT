//! The skill roll against a real Postgres.
//!
//! The verdict's truth table is pure and is tested beside `adjudicate`. What
//! needs a database is that the server reads the level and the target rather
//! than being told them, that a failure's experience and its record land
//! together, and who is refused before a die exists.
//!
//! No test here depends on what the dice show: an opposition of nought cannot
//! be failed and one of a hundred cannot be beaten.

use rand::SeedableRng;
use thunderforge_canvas_core::system_contribution::contribution_for;
use thunderforge_server::graphql::types::RollVerdict;
use thunderforge_server::state::AppState;
use thunderforge_server::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use thunderforge_server::test_support::{db_sync, test_app_state};
use uuid::Uuid;

use super::graphql::{roll_skill_impl, RollForShoesRollSkillInput};
use crate::settings::{upsert, UpsertSettings};
use crate::table::{set, SetDifficulty};
use crate::SYSTEM_ID;

const UNBEATABLE: f64 = 100.0;
const UNFAILABLE: f64 = 0.0;

fn seeded() -> rand::rngs::StdRng {
    rand::rngs::StdRng::seed_from_u64(67)
}

struct Table {
    state: AppState,
    world_id: Uuid,
    gm_id: Uuid,
    player_id: Uuid,
    actor_id: Uuid,
}

/// A Roll for Shoes world, its Game Master, a player who has joined, and one
/// of the Game Master's characters with nothing stored on its sheet.
fn a_table() -> Table {
    let state = test_app_state();
    let mut conn = test_db();
    let gm_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, gm_id);
    play(world_id, SYSTEM_ID);
    let player_id = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");
    let scene_id = insert_test_scene(&mut conn, world_id, gm_id);
    let actor_id = insert_test_actor(&mut conn, world_id, scene_id, gm_id);
    Table {
        state,
        world_id,
        gm_id,
        player_id,
        actor_id,
    }
}

/// Bind the world to `system`.
fn play(world_id: Uuid, system: &'static str) {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET game_system_id = $2 WHERE id = $1",
                world_id,
                system
            )
            .execute(c)
            .await
            .expect("the world changes system");
        })
    })
}

impl Table {
    fn roll(&self, skill_id: &str, opposition: Option<f64>) -> RollForShoesRollSkillInput {
        RollForShoesRollSkillInput {
            world_id: self.world_id,
            actor_id: self.actor_id,
            skill_id: skill_id.to_string(),
            opposition,
        }
    }

    fn store(&self, trait_data: serde_json::Value, xp: i64) {
        let (actor_id, gm_id) = (self.actor_id, self.gm_id);
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_actor_system_data
                         (actor_id, game_system_id, trait_data, resource_data, created_by,
                          updated_by)
                     VALUES ($1, $2, $3, $4, $5, $5)",
                    actor_id,
                    SYSTEM_ID,
                    trait_data,
                    serde_json::json!({ "xp": xp }),
                    gm_id
                )
                .execute(c)
                .await
                .expect("the sheet stores");
            })
        })
    }

    fn settings(&self, tie_succeeds: bool, statuses_enabled: bool) {
        let world_id = self.world_id;
        db_sync(move |c| {
            Box::pin(async move {
                upsert(
                    c,
                    UpsertSettings {
                        world_id,
                        difficulty_mode: "free".to_string(),
                        tie_succeeds,
                        statuses_enabled,
                        skill_slots_enabled: false,
                        starting_skills: serde_json::json!([]),
                        updated_by: None,
                    },
                )
                .await
                .expect("the settings store");
            })
        })
    }

    fn set_difficulty(&self, values: SetDifficulty) {
        db_sync(move |c| {
            Box::pin(async move {
                set(c, values).await.expect("the difficulty stores");
            })
        })
    }

    /// Every roll recorded in this world, as the outcome stored with it.
    fn recorded_outcomes(&self) -> Vec<Option<serde_json::Value>> {
        let world_id = self.world_id;
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT outcome FROM world_roll_records WHERE world_id = $1
                     ORDER BY created_at ASC",
                    world_id
                )
                .fetch_all(c)
                .await
                .expect("the records read")
            })
        })
    }

    fn stored_xp(&self) -> Option<i64> {
        let actor_id = self.actor_id;
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT resource_data FROM world_actor_system_data WHERE actor_id = $1
                     LIMIT 1",
                    actor_id
                )
                .fetch_optional(c)
                .await
                .expect("the sheet reads")
                .flatten()
                .and_then(|data| data.get("xp").and_then(serde_json::Value::as_i64))
            })
        })
    }
}

#[test]
fn the_pack_registers_its_adjudicator() {
    let pack = contribution_for(SYSTEM_ID).expect("the pack is registered");
    assert!(pack.adjudicate.is_some());
}

#[tokio::test]
async fn a_failure_is_paid_its_experience_and_recorded_with_the_roll() {
    let table = a_table();

    let rolled = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("starting-skill", Some(UNBEATABLE)),
        &mut seeded(),
    )
    .await
    .expect("the roll is made");

    let outcome = rolled.roll.outcome.expect("an opposed roll is judged");
    assert_eq!(outcome.verdict, RollVerdict::Failure);
    assert_eq!(outcome.label, "Failure");
    assert_eq!(rolled.opposition, Some(UNBEATABLE));
    assert_eq!(rolled.xp_awarded, 1);
    assert_eq!(rolled.xp, 1);
    // A character nobody had saved: the experience made their row.
    assert_eq!(table.stored_xp(), Some(1));
    assert_eq!(
        table.recorded_outcomes(),
        vec![Some(
            serde_json::json!({ "verdict": "failure", "label": "Failure" })
        )]
    );

    // A second failure adds to what is stored rather than replacing it.
    let again = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("starting-skill", Some(UNBEATABLE)),
        &mut seeded(),
    )
    .await
    .expect("the roll is made");
    assert_eq!(again.xp, 2);
    assert_eq!(table.stored_xp(), Some(2));
}

#[tokio::test]
async fn a_success_pays_nothing_and_leaves_the_rest_of_the_sheet_alone() {
    let table = a_table();
    table.store(
        serde_json::json!({
            "skills": [{ "id": "climb", "name": "Climb", "level": 3, "parentId": null }]
        }),
        4,
    );

    let rolled = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("climb", Some(UNFAILABLE)),
        &mut seeded(),
    )
    .await
    .expect("the roll is made");

    assert_eq!(
        rolled.roll.outcome.expect("judged").verdict,
        RollVerdict::Success
    );
    assert_eq!(rolled.xp_awarded, 0);
    assert_eq!(rolled.xp, 4);
    assert_eq!(table.stored_xp(), Some(4));
    // The pool is the level the server read: three dice, and the caller had
    // no way to ask for more.
    assert_eq!(rolled.roll.dice.len(), 3);
    assert_eq!(rolled.roll.formula, "3d6");
}

#[tokio::test]
async fn with_nothing_to_beat_the_roll_is_recorded_unjudged() {
    let table = a_table();

    let rolled = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("starting-skill", None),
        &mut seeded(),
    )
    .await
    .expect("the roll is made");

    assert!(rolled.roll.outcome.is_none());
    assert_eq!(rolled.opposition, None);
    assert_eq!(rolled.xp_awarded, 0);
    assert_eq!(table.recorded_outcomes(), vec![None]);
    assert_eq!(table.stored_xp(), None, "nothing was written to the sheet");
}

#[tokio::test]
async fn the_game_masters_difficulty_wins_over_what_the_player_sends() {
    let table = a_table();
    table.set_difficulty(SetDifficulty {
        world_id: table.world_id,
        target: 100,
        band: None,
        gm_dice: None,
        set_by: Some(table.gm_id),
    });

    let rolled = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("starting-skill", Some(UNFAILABLE)),
        &mut seeded(),
    )
    .await
    .expect("the roll is made");

    assert_eq!(rolled.opposition, Some(100.0));
    assert_eq!(
        rolled.roll.outcome.expect("judged").verdict,
        RollVerdict::Failure
    );
}

#[tokio::test]
async fn statuses_count_only_in_a_world_that_has_turned_them_on() {
    let table = a_table();
    table.store(
        serde_json::json!({
            "statuses": [{ "id": "s", "name": "Doomed", "modifier": -50 }]
        }),
        0,
    );

    let ignored = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("starting-skill", Some(UNFAILABLE)),
        &mut seeded(),
    )
    .await
    .expect("the roll is made");
    assert_eq!(ignored.modifier, 0);
    assert_eq!(
        ignored.roll.outcome.expect("judged").verdict,
        RollVerdict::Success
    );

    table.settings(false, true);
    let counted = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("starting-skill", Some(UNFAILABLE)),
        &mut seeded(),
    )
    .await
    .expect("the roll is made");
    assert_eq!(counted.modifier, -50);
    assert_eq!(counted.total, counted.roll.result_value - 50.0);
    assert_eq!(
        counted.roll.outcome.expect("judged").verdict,
        RollVerdict::Failure
    );
    assert_eq!(counted.xp, 1);
}

#[tokio::test]
async fn a_skill_the_character_does_not_have_is_refused_before_any_die() {
    let table = a_table();

    let refused = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("made-up", Some(UNBEATABLE)),
        &mut seeded(),
    )
    .await
    .expect_err("no such skill");

    assert_eq!(refused.message, "This character has no such skill");
    assert!(table.recorded_outcomes().is_empty(), "nothing was rolled");
    assert_eq!(table.stored_xp(), None);
}

#[tokio::test]
async fn a_player_cannot_roll_a_character_they_may_not_edit() {
    let table = a_table();

    roll_skill_impl(
        &table.state,
        table.player_id,
        false,
        table.roll("starting-skill", Some(UNBEATABLE)),
        &mut seeded(),
    )
    .await
    .expect_err("the character is not theirs");

    assert!(table.recorded_outcomes().is_empty(), "nothing was rolled");
    assert_eq!(table.stored_xp(), None, "and nothing was paid");
}

#[tokio::test]
async fn a_world_playing_something_else_is_refused() {
    let table = a_table();
    play(table.world_id, "dnd5e");

    let refused = roll_skill_impl(
        &table.state,
        table.gm_id,
        false,
        table.roll("starting-skill", Some(UNBEATABLE)),
        &mut seeded(),
    )
    .await
    .expect_err("not this game");

    assert_eq!(refused.message, "This world is not playing Roll for Shoes");
    assert!(table.recorded_outcomes().is_empty());
}
