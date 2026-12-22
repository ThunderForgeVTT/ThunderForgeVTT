//! Spec 126 T021: what an actor holds, by source and level, what it holds by
//! implication, and a check rolled under a levelled condition.
//!
//! A `_tests.rs` file because it names a game system, which only tests may.

use uuid::Uuid;

use super::*;
use crate::graphql::mutations_roll_check::roll_check_impl;
use crate::graphql::mutations_roll_check::tests::{
    StepRng, state_with_real_packs, world_with_actor,
};
use crate::test_support::db_sync;
use thunderforge_canvas_core::roll_facets::Advantage;

fn systems_dir() -> String {
    state_with_real_packs().directories.systems_dir
}

fn apply(actor: Uuid, by: Uuid, condition: &'static str, level: Option<u8>) {
    db_sync(move |c| {
        Box::pin(async move {
            apply_pg(c, &systems_dir(), actor, condition, by, level)
                .await
                .expect("applied");
        })
    })
}

fn held(actor: Uuid) -> Vec<HeldCondition> {
    db_sync(move |c| {
        Box::pin(async move {
            held_by_actor_pg(c, &systems_dir(), actor)
                .await
                .expect("held")
        })
    })
}

fn one<'a>(held: &'a [HeldCondition], id: &str) -> &'a HeldCondition {
    held.iter()
        .find(|h| h.condition.id == id)
        .unwrap_or_else(|| panic!("{id} is held: {held:?}"))
}

#[tokio::test]
async fn applying_a_levelled_condition_raises_its_level_up_to_the_maximum() {
    let state = state_with_real_packs();
    let (owner, _world, actor) = world_with_actor(&state, "dnd5e");
    apply(actor, owner, "exhaustion", None);
    assert_eq!(one(&held(actor), "exhaustion").level, Some(1));
    apply(actor, owner, "exhaustion", None);
    assert_eq!(one(&held(actor), "exhaustion").level, Some(2));
    apply(actor, owner, "exhaustion", Some(9));
    assert_eq!(one(&held(actor), "exhaustion").level, Some(6));
    apply(actor, owner, "exhaustion", None);
    assert_eq!(one(&held(actor), "exhaustion").level, Some(6));
    apply(actor, owner, "exhaustion", Some(3));
    assert_eq!(one(&held(actor), "exhaustion").level, Some(3));
    // An unlevelled condition has none.
    apply(actor, owner, "poisoned", Some(4));
    assert_eq!(one(&held(actor), "poisoned").level, None);
}

#[tokio::test]
async fn clearing_removes_the_manual_source_only() {
    let state = state_with_real_packs();
    let (owner, _world, actor) = world_with_actor(&state, "dnd5e");
    apply(actor, owner, "poisoned", None);
    let effect_key = Uuid::now_v7().to_string();
    let key = effect_key.clone();
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_actor_conditions (actor_id, condition_id, applied_by, source_key)
                 VALUES ($1, 'poisoned', $2, $3)",
                actor,
                owner,
                key,
            )
            .execute(&mut *c)
            .await
            .expect("an effect's source");
        })
    });
    let both = held(actor);
    assert_eq!(
        one(&both, "poisoned").sources,
        vec!["manual".to_string(), effect_key.clone()]
    );
    db_sync(move |c| {
        Box::pin(async move { clear_pg(c, actor, "poisoned").await.expect("cleared") })
    });
    let after = held(actor);
    assert_eq!(one(&after, "poisoned").sources, vec![effect_key]);
}

#[tokio::test]
async fn implied_conditions_are_held_without_a_source_and_say_what_implies_them() {
    let state = state_with_real_packs();
    let (owner, _world, actor) = world_with_actor(&state, "dnd5e");
    apply(actor, owner, "unconscious", None);
    let held = held(actor);
    let unconscious = one(&held, "unconscious");
    assert_eq!(unconscious.sources, vec!["manual".to_string()]);
    assert!(unconscious.implied.is_empty());
    for implied in ["incapacitated", "prone"] {
        let condition = one(&held, implied);
        assert!(condition.sources.is_empty(), "{implied} is only implied");
        assert_eq!(condition.implied, vec!["unconscious".to_string()]);
    }
    // Only the stored row is stored.
    let rows = db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM world_actor_conditions WHERE actor_id = $1"#,
                actor
            )
            .fetch_one(c)
            .await
            .expect("count")
        })
    });
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn a_check_under_exhaustion_takes_the_penalty_and_names_it() {
    let state = state_with_real_packs();
    let (owner, world, actor) = world_with_actor(&state, "dnd5e");
    apply(actor, owner, "exhaustion", Some(3));
    let resolution = roll_check_impl(
        &state,
        owner,
        false,
        world,
        actor,
        "dexterity".to_string(),
        Advantage::Normal,
        &mut StepRng(11),
    )
    .await
    .expect("rolled");
    // Dexterity 16 is +3; level 3 is −6.
    let die: f64 = resolution.dice[0].final_value as f64;
    assert_eq!(resolution.result_value, die + 3.0 - 6.0);
    let facets = db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT facets AS "facets: Vec<Option<String>>" FROM world_roll_records
                   WHERE world_id = $1"#,
                world
            )
            .fetch_one(c)
            .await
            .expect("the roll")
        })
    });
    assert!(
        facets
            .iter()
            .flatten()
            .any(|f| f == "condition:exhaustion:penalty"),
        "{facets:?}"
    );
}
