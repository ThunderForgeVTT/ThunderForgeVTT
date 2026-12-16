//! `rollDice` and `revealRoll` against a real Postgres.

use super::*;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::{db_sync, test_app_state};

/// Deterministic RNG for tests — `rand_core` 0.10 dropped its old
/// `mock::StepRng`, so this is a minimal always-increasing generator
/// (never actually treated as authoritative; only `rollDice`'s real
/// resolver method uses `rand::rng()`, research.md §3).
struct StepRng(u64);

impl StepRng {
    fn new(start: u64, _step: u64) -> Self {
        StepRng(start)
    }
}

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

#[tokio::test]
async fn non_member_is_rejected_before_any_roll_happens() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let outsider_id = insert_test_user(&mut conn);
    drop(conn);

    let mut rng = StepRng::new(0, 1);
    let result = roll_dice_impl(
        &state,
        outsider_id,
        RollDiceInput {
            world_id,
            formula: "1d20".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await;

    assert!(result.is_err());

    let count = roll_count(&state, world_id);
    assert_eq!(
        count, 0,
        "no roll should have been recorded for a rejected caller"
    );
}

#[tokio::test]
async fn member_can_roll_and_a_record_is_persisted() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    drop(conn);

    let mut rng = StepRng::new(0, 1);
    let resolution = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "1d20".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
    .expect("a world member should be able to roll");

    assert_eq!(resolution.dice.len(), 1);

    let count = roll_count(&state, world_id);
    assert_eq!(count, 1);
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

/// Spec 067 FR-032: what the settle step says is stored with the roll and
/// answered with it, and what else it returns comes back to the caller.
#[tokio::test]
async fn a_settled_roll_stores_its_outcome_with_the_record() {
    use thunderforge_canvas_core::system_contribution::Verdict;

    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    drop(conn);

    let (resolution, seen) = roll_and_settle_pg(
        &state,
        owner_id,
        one_d20(world_id),
        RollMeta::default(),
        &mut StepRng::new(0, 1),
        |_, resolution| {
            let value = roll_value(resolution);
            Box::pin(async move {
                Ok((
                    Some(RollOutcome {
                        verdict: Verdict::CriticalSuccess,
                        label: "Nailed it".to_string(),
                    }),
                    value,
                ))
            })
        },
    )
    .await
    .expect("the roll settles");

    let outcome = resolution.outcome.expect("the outcome is answered");
    assert_eq!(
        outcome.verdict,
        crate::graphql::types::RollVerdict::CriticalSuccess
    );
    assert_eq!(outcome.label, "Nailed it");
    assert_eq!(seen, resolution.result_value, "settle saw the real roll");

    let stored: Option<serde_json::Value> = db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT outcome FROM world_roll_records WHERE world_id = $1 LIMIT 1",
                world_id
            )
            .fetch_one(c)
            .await
            .unwrap()
        })
    });
    assert_eq!(
        stored,
        Some(serde_json::json!({ "verdict": "critical_success", "label": "Nailed it" }))
    );
}

/// A plain `rollDice` is judged by nobody, and says so with a null rather
/// than a made-up verdict.
#[tokio::test]
async fn a_plain_roll_stores_no_outcome() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    drop(conn);

    let resolution = roll_dice_impl(&state, owner_id, one_d20(world_id), &mut StepRng::new(0, 1))
        .await
        .expect("a member rolls");
    assert!(resolution.outcome.is_none());

    let stored: Option<serde_json::Value> = db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT outcome FROM world_roll_records WHERE world_id = $1 LIMIT 1",
                world_id
            )
            .fetch_one(c)
            .await
            .unwrap()
        })
    });
    assert_eq!(stored, None);
}

/// The record and what follows from it land together: a settle step that
/// refuses leaves no roll behind, and takes its own writes with it.
#[tokio::test]
async fn a_refused_settle_leaves_no_record_and_undoes_its_own_writes() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    drop(conn);

    let refused = roll_and_settle_pg(
        &state,
        owner_id,
        one_d20(world_id),
        RollMeta::default(),
        &mut StepRng::new(0, 1),
        move |conn, _| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE worlds SET name = 'Written and then refused' WHERE id = $1",
                    world_id
                )
                .execute(conn)
                .await
                .map_err(|e| e.to_string())?;
                Err::<(Option<RollOutcome>, ()), _>("Not today".to_string())
            })
        },
    )
    .await
    .expect_err("the settle step refused");
    assert_eq!(refused.message, "Not today");

    let count = roll_count(&state, world_id);
    assert_eq!(count, 0);
    let name: String = db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world_id)
                .fetch_one(c)
                .await
                .unwrap()
        })
    });
    assert_ne!(name, "Written and then refused");
}

#[tokio::test]
async fn malformed_formula_produces_zero_rows() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    drop(conn);

    let mut rng = StepRng::new(0, 1);
    let result = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "1d20 +".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await;
    assert!(result.is_err());

    let count = roll_count(&state, world_id);
    assert_eq!(count, 0);
}

#[tokio::test]
async fn two_rolls_from_different_users_are_independent_records() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let other_id = insert_test_user(&mut conn);
    crate::test_support::pg::insert_test_world_member(&mut conn, world_id, other_id, "Player");
    drop(conn);

    let mut rng_a = StepRng::new(0, 1);
    roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "1d20".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng_a,
    )
    .await
    .unwrap();

    let mut rng_b = StepRng::new(0, 1);
    roll_dice_impl(
        &state,
        other_id,
        RollDiceInput {
            world_id,
            formula: "1d20".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng_b,
    )
    .await
    .unwrap();

    let records = rolls_of(world_id);
    assert_eq!(records.len(), 2);
    assert_ne!(records[0].triggered_by, records[1].triggered_by);
}

/// US3 (T021): `RollDiceInput.bindings` correctly maps into
/// `resolve()`'s `PlaceholderBindings`, and a missing placeholder
/// surfaces as a specific, distinguishable error message rather than
/// a generic failure.
#[tokio::test]
async fn placeholder_bindings_flow_through_and_missing_ones_are_specific_errors() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    drop(conn);

    let mut rng = StepRng::new(0, 1);
    let low = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "1d20 + STAT".to_string(),
            bindings: Some(vec![PlaceholderBindingInput {
                name: "STAT".to_string(),
                value: 3.0,
            }]),
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
    .unwrap();

    let mut rng = StepRng::new(0, 1);
    let high = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "1d20 + STAT".to_string(),
            bindings: Some(vec![PlaceholderBindingInput {
                name: "STAT".to_string(),
                value: 8.0,
            }]),
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
    .unwrap();

    assert_eq!(high.result_value - low.result_value, 5.0);

    let mut rng = StepRng::new(0, 1);
    let err = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "1d20 + STAT".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
    .unwrap_err();
    assert!(
        err.message.contains("STAT"),
        "error should name the missing placeholder: {}",
        err.message
    );
}

/// US3 (T022, SC-005): a spec 013 Item Effect-style formula (attack
/// roll with a stat + flat modifiers placeholder) resolves through
/// `rollDice` with no schema changes needed on either side.
#[tokio::test]
async fn spec_013_item_effect_formula_resolves_unchanged() {
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    drop(conn);

    // A "Longsword" damage effect's stored formula (spec 013).
    let mut rng = StepRng::new(0, 1);
    let damage = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "2d8".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
    .unwrap();
    assert_eq!(damage.dice.len(), 2);

    // An attack-roll effect's stored formula.
    let mut rng = StepRng::new(0, 1);
    let attack = roll_dice_impl(
        &state,
        owner_id,
        RollDiceInput {
            world_id,
            formula: "1d20 + STAT + MODIFIERS".to_string(),
            bindings: Some(vec![
                PlaceholderBindingInput {
                    name: "STAT".to_string(),
                    value: 3.0,
                },
                PlaceholderBindingInput {
                    name: "MODIFIERS".to_string(),
                    value: 2.0,
                },
            ]),
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
    .unwrap();
    assert_eq!(attack.dice.len(), 1);
}

// ------------------------------------------------------------------
// Spec 081 T009 and T033: a roll is announced, and the GM can show it.
// ------------------------------------------------------------------

use crate::test_support::pg::insert_test_world_member;

/// Every roll this world recorded, in no particular order.
fn rolls_of(world_id: Uuid) -> Vec<RollRecord> {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_as!(
                RollRecord,
                r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                      result_value, created_at, outcome, visibility, label, revealed_at,
                      revealed_by, actor_id, roll_kind, check_id,
                      facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                      speaker_token_id, speaker_label
                   FROM world_roll_records WHERE world_id = $1"#,
                world_id
            )
            .fetch_all(c)
            .await
            .unwrap()
        })
    })
}

/// The roll events this world recorded, as `(code, payload)`.
fn roll_events(_state: &AppState, world_id: Uuid) -> Vec<(i32, serde_json::Value)> {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "SELECT event_code, token_event FROM world_events
                 WHERE world_id = $1 AND event_code = ANY($2) ORDER BY id ASC",
                world_id,
                &[EVENT_CODE_ROLL_MADE, EVENT_CODE_ROLL_REVEALED][..],
            )
            .fetch_all(c)
            .await
            .unwrap()
        })
    })
    .into_iter()
    .map(|row| (row.event_code, row.token_event.unwrap_or_default()))
    .collect()
}

fn newest_roll(_state: &AppState, world_id: Uuid) -> RollRecord {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_as!(
                RollRecord,
                r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                      result_value, created_at, outcome, visibility, label, revealed_at,
                      revealed_by, actor_id, roll_kind, check_id,
                      facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                      speaker_token_id, speaker_label
                   FROM world_roll_records WHERE world_id = $1
                   ORDER BY created_at DESC LIMIT 1"#,
                world_id
            )
            .fetch_one(c)
            .await
            .unwrap()
        })
    })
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

/// A GM and a player at one table.
fn gm_and_player(_state: &AppState) -> (Uuid, Uuid, Uuid) {
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, player, "Player");
    (world, gm, player)
}

async fn roll_as(
    state: &AppState,
    who: Uuid,
    world_id: Uuid,
    visibility: Option<RollVisibility>,
    label: Option<&str>,
) -> GraphQLResult<GraphQLRollResolution> {
    let mut rng = StepRng::new(0, 1);
    roll_dice_impl(
        state,
        who,
        RollDiceInput {
            world_id,
            formula: "1d20".to_string(),
            bindings: None,
            visibility,
            label: label.map(str::to_string),
            speaker_token_id: None,
        },
        &mut rng,
    )
    .await
}

#[tokio::test]
async fn a_roll_is_announced_once_with_its_id_and_visibility_only() {
    let state = test_app_state();
    let (world, _gm, player) = gm_and_player(&state);

    roll_as(&state, player, world, None, Some("  Stealth  "))
        .await
        .unwrap();

    let row = newest_roll(&state, world);
    assert_eq!(row.visibility, "everyone", "no visibility means everyone");
    assert_eq!(
        row.label.as_deref(),
        Some("Stealth"),
        "the label is trimmed"
    );

    let events = roll_events(&state, world);
    assert_eq!(events.len(), 1);
    let (code, payload) = &events[0];
    assert_eq!(*code, EVENT_CODE_ROLL_MADE);
    assert_eq!(
        payload,
        &serde_json::json!({ "rollId": row.id, "visibility": "everyone" }),
        "the event names the roll and nothing of its dice (FR-002)"
    );
}

#[tokio::test]
async fn a_refused_roll_records_no_row_and_no_event() {
    let state = test_app_state();
    let (world, _gm, player) = gm_and_player(&state);

    // A player may not hide a roll from the GM.
    assert!(
        roll_as(&state, player, world, Some(RollVisibility::GmOnly), None)
            .await
            .is_err()
    );
    // A label past the limit.
    let long = "x".repeat(MAX_ROLL_LABEL + 1);
    assert!(
        roll_as(&state, player, world, None, Some(&long))
            .await
            .is_err()
    );
    // A formula that does not parse.
    let mut rng = StepRng::new(0, 1);
    assert!(
        roll_dice_impl(
            &state,
            player,
            RollDiceInput {
                world_id: world,
                formula: "1d".to_string(),
                bindings: None,
                visibility: None,
                label: None,
                speaker_token_id: None,
            },
            &mut rng,
        )
        .await
        .is_err()
    );

    assert_eq!(roll_count(&state, world), 0);
    assert!(roll_events(&state, world).is_empty());
}

#[tokio::test]
async fn the_gm_reveals_a_hidden_roll_once_and_it_is_unchanged() {
    let state = test_app_state();
    let (world, gm, player) = gm_and_player(&state);

    roll_as(&state, player, world, Some(RollVisibility::GmEyes), None)
        .await
        .unwrap();
    let before = newest_roll(&state, world);

    // A player may not show it.
    assert!(
        reveal_roll_impl(&state, player, false, world, before.id)
            .await
            .is_err()
    );

    let shown = reveal_roll_impl(&state, gm, false, world, before.id)
        .await
        .unwrap();
    assert!(shown.revealed_at.is_some());
    assert!(shown.revealed_by_name.is_some());

    let after = newest_roll(&state, world);
    assert_eq!(after.revealed_by, Some(gm));
    assert_eq!(after.detail, before.detail, "the dice never change");
    assert_eq!(after.result_value, before.result_value);
    assert_eq!(after.created_at, before.created_at);
    assert_eq!(
        after.visibility, "gm_eyes",
        "and it keeps how it was rolled"
    );

    // Shown twice is shown once.
    reveal_roll_impl(&state, gm, false, world, before.id)
        .await
        .unwrap();
    let events = roll_events(&state, world);
    assert_eq!(
        events,
        vec![
            (
                EVENT_CODE_ROLL_MADE,
                serde_json::json!({ "rollId": before.id, "visibility": "gm_eyes" })
            ),
            (
                EVENT_CODE_ROLL_REVEALED,
                serde_json::json!({ "rollId": before.id, "visibility": "gm_eyes" })
            ),
        ]
    );
}

#[tokio::test]
async fn an_admin_reveals_and_an_open_roll_has_nothing_to_reveal() {
    let state = test_app_state();
    let (world, gm, player) = gm_and_player(&state);
    let admin = {
        let mut conn = test_db();
        insert_test_user(&mut conn)
    };

    roll_as(&state, gm, world, Some(RollVisibility::GmOnly), None)
        .await
        .unwrap();
    let hidden = newest_roll(&state, world);
    reveal_roll_impl(&state, admin, true, world, hidden.id)
        .await
        .unwrap();
    assert_eq!(newest_roll(&state, world).revealed_by, Some(admin));

    roll_as(&state, player, world, None, None).await.unwrap();
    let open = newest_roll(&state, world);
    reveal_roll_impl(&state, gm, false, world, open.id)
        .await
        .unwrap();
    assert!(newest_roll(&state, world).revealed_at.is_none());

    let revealed = roll_events(&state, world)
        .into_iter()
        .filter(|(code, _)| *code == EVENT_CODE_ROLL_REVEALED)
        .count();
    assert_eq!(revealed, 1, "only the hidden roll was revealed");
}

/// Spec 084 T042: a roll and its reroll are one roll to the table, so
/// revealing either reveals both, each with its own event.
#[tokio::test]
async fn revealing_a_roll_reveals_its_reroll_and_the_reverse() {
    let state = test_app_state();
    let (world, gm, player) = gm_and_player(&state);

    let chain = |original: Uuid, reroll: Uuid| {
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE world_roll_records SET reroll_of = $2, reroll_spent = 'inspiration'
                     WHERE id = $1",
                    reroll,
                    original,
                )
                .execute(c)
                .await
                .unwrap();
            })
        })
    };
    let mut pair = Vec::new();
    for _ in 0..2 {
        let mut ids = Vec::new();
        for _ in 0..2 {
            roll_as(&state, player, world, Some(RollVisibility::GmEyes), None)
                .await
                .unwrap();
            ids.push(newest_roll(&state, world).id);
        }
        chain(ids[0], ids[1]);
        pair.push(ids);
    }

    // Revealing the reroll reveals the original; then the reverse.
    reveal_roll_impl(&state, gm, false, world, pair[0][1])
        .await
        .unwrap();
    let shown = reveal_roll_impl(&state, gm, false, world, pair[1][0])
        .await
        .unwrap();
    assert_eq!(shown.id, pair[1][0]);
    assert!(shown.revealed_at.is_some());

    for id in pair.iter().flatten() {
        let id = *id;
        let revealed_by: Option<Uuid> = db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT revealed_by FROM world_roll_records WHERE id = $1",
                    id
                )
                .fetch_one(c)
                .await
                .unwrap()
            })
        });
        assert_eq!(revealed_by, Some(gm), "roll {id} was revealed");
    }
    let revealed: Vec<_> = roll_events(&state, world)
        .into_iter()
        .filter(|(code, _)| *code == EVENT_CODE_ROLL_REVEALED)
        .map(|(_, payload)| payload["rollId"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(revealed.len(), 4, "one event per roll");
    for id in pair.iter().flatten() {
        assert!(revealed.contains(&id.to_string()));
    }
}

// ============================================================================
// Spec 088 US5: the GM clears the feed (T064, T066).
// ============================================================================

fn world_cleared_at(_state: &AppState, world_id: Uuid) -> Option<chrono::DateTime<chrono::Utc>> {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT rolls_cleared_at FROM worlds WHERE id = $1",
                world_id
            )
            .fetch_one(c)
            .await
            .unwrap()
        })
    })
}

fn clear_events(_state: &AppState, world_id: Uuid) -> Vec<serde_json::Value> {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = $2",
                world_id,
                crate::world_events::EVENT_CODE_ROLLS_CLEARED,
            )
            .fetch_all(c)
            .await
            .unwrap()
        })
    })
    .into_iter()
    .map(Option::unwrap_or_default)
    .collect()
}

fn attack_count(_state: &AppState, world_id: Uuid) -> i64 {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM world_attacks WHERE world_id = $1"#,
                world_id
            )
            .fetch_one(c)
            .await
            .unwrap()
        })
    })
}

#[tokio::test]
async fn the_gm_clears_the_rolls_without_deleting_one() {
    let state = test_app_state();
    let (world, gm, player) = gm_and_player(&state);
    roll_as(&state, player, world, None, None).await.unwrap();
    roll_as(&state, gm, world, Some(RollVisibility::GmOnly), None)
        .await
        .unwrap();
    let (rolls, attacks) = (roll_count(&state, world), attack_count(&state, world));

    let result = clear_world_rolls_impl(&state, gm, false, world)
        .await
        .expect("the GM may clear");

    let stored = world_cleared_at(&state, world).expect("the clear is stored");
    assert_eq!(result.cleared_at, stored);
    assert_eq!(
        clear_events(&state, world),
        vec![serde_json::json!({ "clearedAt": stored.to_rfc3339() })],
        "one event 39, carrying the time and nothing else"
    );
    // FR-041: withheld, not deleted.
    assert_eq!(roll_count(&state, world), rolls);
    assert_eq!(attack_count(&state, world), attacks);

    // A later clear moves the time forward.
    let again = clear_world_rolls_impl(&state, gm, false, world)
        .await
        .unwrap();
    assert!(again.cleared_at > stored);
}

#[tokio::test]
async fn a_site_admin_may_clear_a_world_they_do_not_sit_at() {
    let state = test_app_state();
    let (world, _gm, _player) = gm_and_player(&state);
    let admin = insert_test_user(&mut test_db());
    clear_world_rolls_impl(&state, admin, true, world)
        .await
        .expect("an admin may clear");
    assert!(world_cleared_at(&state, world).is_some());
}

#[tokio::test]
async fn a_player_and_a_demoted_gm_may_not_clear() {
    let state = test_app_state();
    let (world, _gm, player) = gm_and_player(&state);
    let co_gm = insert_test_user(&mut test_db());
    insert_test_world_member(&mut test_db(), world, co_gm, "GM");
    clear_world_rolls_impl(&state, co_gm, false, world)
        .await
        .expect("a GM may clear");
    let first = world_cleared_at(&state, world);

    // Demoted: asked per request, so the old role counts for nothing.
    sqlx::query!(
        "UPDATE world_members SET role = 'Player' WHERE world_id = $1 AND user_id = $2",
        world,
        co_gm,
    )
    .execute(&state.pg)
    .await
    .unwrap();

    for who in [player, co_gm] {
        let refused = clear_world_rolls_impl(&state, who, false, world)
            .await
            .expect_err("only those who run the world clear it");
        assert_eq!(refused.message, "Only the GM can clear the rolls.");
    }
    assert_eq!(world_cleared_at(&state, world), first, "nothing moved");
    assert_eq!(clear_events(&state, world).len(), 1);
}

#[tokio::test]
async fn a_paused_world_is_not_cleared() {
    let state = test_app_state();
    let (world, gm, _player) = gm_and_player(&state);
    let operator = insert_test_user(&mut test_db());
    crate::play_pause::pause_world_pg(
        &mut *crate::db::acquire(&state.pg).await.unwrap(),
        operator,
        world,
        "Stopping play.",
        crate::play_pause::TriggerDetail::operator(),
    )
    .await
    .expect("paused");

    let refused = clear_world_rolls_impl(&state, gm, false, world)
        .await
        .expect_err("a pause stops a clear");
    // The same refusal every gated write gives (`play_pause::gate`).
    assert!(refused.message.contains("paused"), "{}", refused.message);
    assert!(world_cleared_at(&state, world).is_none());
    assert!(clear_events(&state, world).is_empty());
}

/// T066 (FR-043): a cleared roll cannot be revealed.
#[tokio::test]
async fn a_cleared_roll_is_not_revealed() {
    let state = test_app_state();
    let (world, gm, _player) = gm_and_player(&state);
    roll_as(&state, gm, world, Some(RollVisibility::GmOnly), None)
        .await
        .unwrap();
    let hidden = newest_roll(&state, world);
    clear_world_rolls_impl(&state, gm, false, world)
        .await
        .unwrap();

    let refused = reveal_roll_impl(&state, gm, false, world, hidden.id)
        .await
        .expect_err("a cleared roll is not revealed");
    assert_eq!(refused.message, "That roll was cleared.");
    assert!(newest_roll(&state, world).revealed_at.is_none());
}
