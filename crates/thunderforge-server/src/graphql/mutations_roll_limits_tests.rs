//! `rollDice` refuses a caller's formula over the length or depth bound
//! with a fixed error, and rolls and records nothing.

use super::*;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::{db_sync, test_app_state};

struct StepRng(u64);

impl rand::TryRng for StepRng {
    type Error = std::convert::Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        self.0 = self.0.wrapping_add(1);
        Ok(self.0 as u32)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(self.try_next_u32()? as u64)
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        for b in dest.iter_mut() {
            *b = self.try_next_u32()? as u8;
        }
        Ok(())
    }
}

fn one_d20(world_id: Uuid) -> RollDiceInput {
    RollDiceInput {
        world_id,
        formula: "1d20".to_string(),
        bindings: None,
        visibility: None,
        label: None,
        speaker_token_id: None,
    }
}

/// A caller's formula over the length bound is refused first, before the
/// world or the caller is looked at, and nothing is rolled or recorded.
#[tokio::test]
async fn an_overlong_formula_is_refused_before_anything_else() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let outsider_id = insert_test_user(&mut conn);

    for (user, formula) in [
        (outsider_id, format!("1d20{}", " ".repeat(2_000))),
        (owner_id, "(".repeat(10_000)),
    ] {
        let err = roll_dice_impl(
            &state,
            user,
            RollDiceInput {
                formula,
                ..one_d20(world_id)
            },
            &mut StepRng(0),
        )
        .await
        .err()
        .expect("an overlong formula is refused");
        assert!(
            err.message.contains("longer than 1000 characters"),
            "{}",
            err.message
        );
    }
    assert_eq!(roll_count(&state, world_id), 0);
}

/// Deep nesting inside the length bound is refused with a fixed error.
#[tokio::test]
async fn a_deeply_nested_formula_is_refused_and_rolls_nothing() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let formula = format!("{}1d6{}", "(".repeat(400), ")".repeat(400));
    let err = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            formula,
            ..one_d20(world_id)
        },
        &mut StepRng(0),
    )
    .await
    .err()
    .expect("a deeply nested formula is refused");
    assert!(err.message.contains("nested too deeply"), "{}", err.message);
    assert_eq!(roll_count(&state, world_id), 0);
}
fn roll_count(_state: &AppState, world_id: Uuid) -> i64 {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM world_roll_records WHERE world_id = $1"#,
                world_id
            )
            .fetch_one(c)
            .await
            .unwrap()
        })
    })
}
