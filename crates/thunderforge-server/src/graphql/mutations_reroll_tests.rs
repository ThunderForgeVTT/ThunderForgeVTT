//! Spec 084 T039: `rerollRoll` spends Heroic Inspiration on the maker's own
//! check, in one transaction, once — or refuses and writes nothing.

use std::sync::Arc;

use chrono::{Duration, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use super::*;
use crate::graphql::mutations_roll::{RollDiceInput, roll_dice_impl};
use crate::graphql::mutations_roll_check::roll_check_impl;
use crate::graphql::mutations_roll_check::tests::{
    StepRng, state_with_real_packs, world_with_actor,
};
use crate::models::RollRecord;
use crate::play_pause::{TriggerDetail, pause_world_pg};
use crate::rolls::reroll::{NO_LONGER_ACTS, TOO_LATE};
use crate::rolls::visibility::{RollFacts, RollView, Viewer, view_of};
use crate::test_support::pg::{insert_test_user, insert_test_world_member, test_db};
use thunderforge_canvas_core::roll_facets::Advantage;

/// A 5e world, its GM, a player with Editor on the one actor, and the
/// actor holding Heroic Inspiration.
struct Table {
    state: Arc<AppState>,
    gm: Uuid,
    player: Uuid,
    world: Uuid,
    actor: Uuid,
}

async fn a_table() -> Table {
    let state = state_with_real_packs();
    let (gm, world, actor) = world_with_actor(&state, "dnd5e");
    let mut db = test_db();
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");
    let now = Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, created_at, updated_at)
         VALUES ($1, $2, $3, 'Editor', $4, $4)",
        Uuid::now_v7(),
        actor,
        player,
        now,
    )
    .execute(&state.pg)
    .await
    .unwrap();
    let table = Table {
        state: Arc::new(state),
        gm,
        player,
        world,
        actor,
    };
    table.inspire(true).await;
    table
}

impl Table {
    async fn set_traits(&self, traits: Value) {
        sqlx::query!(
            "UPDATE world_actor_system_data SET trait_data = $2 WHERE actor_id = $1",
            self.actor,
            traits,
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    async fn traits(&self) -> Value {
        sqlx::query_scalar!(
            "SELECT trait_data FROM world_actor_system_data WHERE actor_id = $1",
            self.actor
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap()
        .unwrap_or(Value::Null)
    }

    async fn inspire(&self, inspired: bool) {
        self.set_traits(json!({ "level": 5, "inspiration": inspired }))
            .await;
    }

    async fn inspired(&self) -> Value {
        self.traits().await["inspiration"].clone()
    }

    async fn check(&self, who: Uuid, advantage: Advantage) -> RollRecord {
        roll_check_impl(
            &self.state,
            who,
            false,
            self.world,
            self.actor,
            "stealth".to_string(),
            advantage,
            &mut StepRng(11),
        )
        .await
        .unwrap();
        self.rolls().await.pop().unwrap()
    }

    async fn rolls(&self) -> Vec<RollRecord> {
        sqlx::query_as!(
            RollRecord,
            r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                      result_value, created_at, outcome, visibility, label, revealed_at,
                      revealed_by, actor_id, roll_kind, check_id,
                      facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                      speaker_token_id, speaker_label
               FROM world_roll_records WHERE world_id = $1 ORDER BY created_at ASC"#,
            self.world
        )
        .fetch_all(&self.state.pg)
        .await
        .unwrap()
    }

    async fn events(&self, code: i32) -> i64 {
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM world_events
               WHERE world_id = $1 AND event_code = $2"#,
            self.world,
            code
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap()
    }

    async fn reroll(&self, who: Uuid, roll: &RollRecord) -> GraphQLResult<WorldRoll> {
        self.reroll_at(who, roll, Utc::now()).await
    }

    async fn reroll_at(
        &self,
        who: Uuid,
        roll: &RollRecord,
        now: chrono::DateTime<Utc>,
    ) -> GraphQLResult<WorldRoll> {
        reroll_roll_impl(
            &self.state,
            who,
            false,
            RerollRequest {
                world_id: self.world,
                roll_id: roll.id,
                spend: "inspiration".to_string(),
            },
            &mut StepRng(977),
            now,
        )
        .await
    }

    /// Refused with `sentence`, with nothing spent and nothing recorded.
    async fn refused(&self, who: Uuid, roll: &RollRecord, sentence: &str) {
        let before = self.rolls().await.len();
        let error = self.reroll(who, roll).await.unwrap_err();
        assert_eq!(error.message, sentence);
        assert_eq!(self.rolls().await.len(), before, "no roll was recorded");
        assert_eq!(self.inspired().await, json!(true), "nothing was spent");
    }
}

fn faces(roll: &RollRecord) -> Vec<i64> {
    roll.detail["dice"]
        .as_array()
        .unwrap()
        .iter()
        .map(|die| die["final_value"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn heroic_inspiration_rerolls_a_check_and_is_spent() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    let sheet_events = table.events(26).await;
    let roll_events = table.events(36).await;

    let shown = table.reroll(table.player, &first).await.unwrap();

    assert_eq!(table.inspired().await, json!(false));
    let rolls = table.rolls().await;
    assert_eq!(rolls.len(), 2);
    let second = &rolls[1];
    assert_eq!(shown.id, second.id);
    assert_eq!(second.reroll_of, Some(first.id));
    assert_eq!(second.reroll_spent.as_deref(), Some("inspiration"));
    let mut facets = first.facet_ids();
    facets.push("inspiration".to_string());
    assert_eq!(second.facet_ids(), facets);
    assert_eq!(second.visibility, first.visibility);
    assert_eq!(second.label, first.label);
    assert_eq!(second.actor_id, first.actor_id);
    assert_eq!(second.check_id, first.check_id);
    assert_eq!(second.triggered_by, table.player);
    assert_eq!(faces(second).len(), faces(&first).len());
    assert_eq!(table.events(26).await, sheet_events + 1);
    assert_eq!(table.events(36).await, roll_events + 1);
    assert_eq!(
        shown.spent.map(|spent| spent.label),
        Some("Heroic Inspiration".to_string())
    );
}

#[tokio::test]
async fn with_advantage_only_the_lower_d20_is_rolled_again() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Advantage).await;
    let before = faces(&first);
    assert_eq!(before.len(), 2, "two d20s were rolled");
    let lower = if before[1] < before[0] { 1 } else { 0 };

    table.reroll(table.player, &first).await.unwrap();

    let after = faces(&table.rolls().await[1]);
    assert_eq!(after[1 - lower], before[1 - lower], "the higher die stays");
    assert!(table.rolls().await[1].formula.contains("kh1"));
}

#[tokio::test]
async fn a_roll_is_rerolled_once_and_the_second_spend_is_kept() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    table.reroll(table.player, &first).await.unwrap();
    table.inspire(true).await;
    table
        .refused(table.player, &first, "This roll has already been rerolled.")
        .await;
    let second = table.rolls().await.pop().unwrap();
    table
        .refused(
            table.player,
            &second,
            "Heroic Inspiration has already been spent on this roll.",
        )
        .await;
}

#[tokio::test]
async fn only_the_maker_of_a_sheets_d20_test_may_reroll_it() {
    let table = a_table().await;
    let players_roll = table.check(table.player, Advantage::Normal).await;
    let other = {
        let mut conn = test_db();
        let other = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, table.world, other, "Player");
        other
    };
    table.refused(other, &players_roll, ONLY_MAKER).await;
    table.refused(table.gm, &players_roll, ONLY_MAKER).await;

    roll_dice_impl(
        &table.state,
        table.player,
        RollDiceInput {
            world_id: table.world,
            formula: "1d20".to_string(),
            bindings: None,
            visibility: None,
            label: None,
            speaker_token_id: None,
        },
        &mut StepRng(5),
    )
    .await
    .unwrap();
    let free = table.rolls().await.pop().unwrap();
    table.refused(table.player, &free, ONLY_MAKER).await;
}

#[tokio::test]
async fn a_damage_roll_is_not_rerolled() {
    let table = a_table().await;
    let check = table.check(table.player, Advantage::Normal).await;
    let damage = {
        let mut record = NewRollRecord::plain(
            table.world,
            table.player,
            "1d8".to_string(),
            check.detail.clone(),
            "total",
            4.0,
        );
        RollMeta {
            actor_id: Some(table.actor),
            roll_kind: Some(RollKind::Damage),
            ..RollMeta::default()
        }
        .write_to(&mut record);
        let mut conn = table.state.pg.acquire().await.unwrap();
        insert_roll(&mut conn, &record).await.unwrap()
    };
    table.refused(table.player, &damage, NOT_A_D20_TEST).await;
}

#[tokio::test]
async fn a_table_that_does_not_use_inspiration_cannot_spend_it() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    let now = Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_system_settings (world_id, system_id, key, value, created_at, updated_at)
         VALUES ($1, 'dnd5e', 'inspiration', $2, $3, $3)",
        table.world,
        json!(false),
        now,
    )
    .execute(&table.state.pg)
    .await
    .unwrap();
    table
        .refused(
            table.player,
            &first,
            "This table does not use Heroic Inspiration.",
        )
        .await;
}

#[tokio::test]
async fn a_paused_world_rerolls_nothing() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    let mut db = test_db();
    let operator = insert_test_user(&mut db);
    sqlx::query!("UPDATE users SET is_admin = true WHERE id = $1", operator)
        .execute(&table.state.pg)
        .await
        .unwrap();
    insert_test_world_member(&mut db, table.world, operator, "Player");
    let mut conn = table.state.pg.acquire().await.unwrap();
    pause_world_pg(
        &mut conn,
        operator,
        table.world,
        "Stopping play.",
        TriggerDetail::operator(),
    )
    .await
    .expect("paused");
    drop(conn);
    let before = table.rolls().await.len();
    assert!(table.reroll(table.player, &first).await.is_err());
    assert_eq!(table.rolls().await.len(), before);
    assert_eq!(table.inspired().await, json!(true));
}

#[tokio::test]
async fn the_window_is_two_minutes() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    let late = first.created_at + Duration::seconds(121);
    let error = table
        .reroll_at(table.player, &first, late)
        .await
        .unwrap_err();
    assert_eq!(error.message, TOO_LATE);
    assert_eq!(table.inspired().await, json!(true));
    let in_time = first.created_at + Duration::seconds(119);
    table
        .reroll_at(table.player, &first, in_time)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_player_who_lost_the_sheet_cannot_spend_from_it() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    sqlx::query!(
        "DELETE FROM world_actor_permissions WHERE user_id = $1",
        table.player
    )
    .execute(&table.state.pg)
    .await
    .unwrap();
    table.refused(table.player, &first, NO_LONGER_ACTS).await;
}

#[tokio::test]
async fn a_gms_eyes_roll_rerolled_is_still_for_the_gms_eyes() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    sqlx::query!(
        "UPDATE world_roll_records SET visibility = 'gm_eyes' WHERE id = $1",
        first.id
    )
    .execute(&table.state.pg)
    .await
    .unwrap();

    table.reroll(table.player, &first).await.unwrap();

    let second = table.rolls().await.pop().unwrap();
    assert_eq!(second.visibility, "gm_eyes");
    let facts = RollFacts {
        roller: second.triggered_by,
        visibility: Visibility::parse(&second.visibility),
        revealed: false,
    };
    let another = Viewer {
        user_id: Uuid::now_v7(),
        is_gm: false,
        is_admin: false,
    };
    assert_eq!(view_of(facts, another), RollView::Masked);
}

/// SC-003: however many ask at once, one reroll lands and one spend is made.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hundred_rerolls_at_once_make_one() {
    let table = Arc::new(a_table().await);
    let first = table.check(table.player, Advantage::Normal).await;
    let sheet_events = table.events(26).await;

    let calls: Vec<_> = (0..100)
        .map(|_| {
            let table = Arc::clone(&table);
            let first = first.clone();
            tokio::spawn(async move { table.reroll(table.player, &first).await.is_ok() })
        })
        .collect();
    let mut landed = 0;
    for call in calls {
        if call.await.unwrap() {
            landed += 1;
        }
    }

    assert_eq!(landed, 1);
    assert_eq!(table.rolls().await.len(), 2);
    assert_eq!(table.events(26).await, sheet_events + 1);
    assert_eq!(table.inspired().await, json!(false));
}

// Spec 084 T051: the Lucky feat's Luck Points, through the same mutation.

impl Table {
    /// The actor has the Lucky feat, `used` of its three points spent, and
    /// Heroic Inspiration too.
    async fn lucky(&self, used: i64) {
        self.set_traits(json!({
            "level": 5,
            "facets": ["lucky"],
            "luck_points_used": used,
            "inspiration": true,
        }))
        .await;
    }

    async fn luck_used(&self) -> Value {
        self.traits().await["luck_points_used"].clone()
    }

    async fn spend(&self, roll: &RollRecord, spend: &str) -> GraphQLResult<WorldRoll> {
        reroll_roll_impl(
            &self.state,
            self.player,
            false,
            RerollRequest {
                world_id: self.world,
                roll_id: roll.id,
                spend: spend.to_string(),
            },
            &mut StepRng(977),
            Utc::now(),
        )
        .await
    }

    async fn offers(&self, roll: &RollRecord) -> Vec<String> {
        let mut conn = self.state.pg.acquire().await.unwrap();
        let viewer = Viewer {
            user_id: self.player,
            is_gm: false,
            is_admin: false,
        };
        crate::rolls::reroll::offers_from_db_pg(
            &mut conn,
            &self.state.directories.systems_dir,
            "dnd5e",
            viewer,
            roll,
            None,
            Utc::now(),
        )
        .await
        .unwrap()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
    }
}

#[tokio::test]
async fn a_luck_point_adds_a_d20_keeps_the_highest_and_keeps_the_dice() {
    let table = a_table().await;
    table.lucky(0).await;
    let first = table.check(table.player, Advantage::Normal).await;
    assert_eq!(table.offers(&first).await, ["inspiration", "luck_point"]);

    table.spend(&first, "luck_point").await.unwrap();

    let second = table.rolls().await.pop().unwrap();
    assert!(
        second.formula.contains("2d20kh1"),
        "the new formula is {}",
        second.formula
    );
    assert_eq!(second.reroll_spent.as_deref(), Some("luck_point"));
    let before = &first.detail["dice"][0];
    let after = &second.detail["dice"][0];
    assert_eq!(after["final_value"], before["final_value"]);
    assert_eq!(
        after["rolls"], before["rolls"],
        "the first die's chain is kept"
    );
    assert_eq!(faces(&second).len(), 2);
    assert_eq!(table.luck_used().await, json!(1));
}

#[tokio::test]
async fn three_luck_points_buy_three_rerolls_and_no_fourth() {
    let table = a_table().await;
    table.lucky(0).await;
    for _ in 0..3 {
        let roll = table.check(table.player, Advantage::Normal).await;
        table.spend(&roll, "luck_point").await.unwrap();
    }
    assert_eq!(table.luck_used().await, json!(3));
    let fourth = table.check(table.player, Advantage::Normal).await;
    assert!(
        !table
            .offers(&fourth)
            .await
            .contains(&"luck_point".to_string())
    );
    let error = table.spend(&fourth, "luck_point").await.unwrap_err();
    assert!(
        error.message.ends_with(" has no Luck Points left."),
        "{}",
        error.message
    );
}

#[tokio::test]
async fn inspiration_then_luck_is_allowed_and_luck_twice_is_not() {
    let table = a_table().await;
    table.lucky(0).await;
    let first = table.check(table.player, Advantage::Normal).await;
    table.spend(&first, "inspiration").await.unwrap();
    let second = table.rolls().await.pop().unwrap();
    assert_eq!(table.offers(&second).await, ["luck_point"]);
    table.spend(&second, "luck_point").await.unwrap();
    let third = table.rolls().await.pop().unwrap();
    assert_eq!(third.reroll_of, Some(second.id));
    assert!(table.offers(&third).await.is_empty());

    let error = table.spend(&third, "luck_point").await.unwrap_err();
    assert_eq!(
        error.message,
        "Luck Point has already been spent on this roll."
    );
    assert_eq!(table.luck_used().await, json!(1));
}

#[tokio::test]
async fn a_luck_point_is_not_offered_or_spent_at_disadvantage() {
    let table = a_table().await;
    table.lucky(0).await;
    let first = table.check(table.player, Advantage::Disadvantage).await;
    assert_eq!(table.offers(&first).await, ["inspiration"]);
    let error = table.spend(&first, "luck_point").await.unwrap_err();
    assert_eq!(
        error.message,
        "A Luck Point does nothing on a roll made with disadvantage."
    );
    assert_eq!(table.luck_used().await, json!(0));
}

/// Spec 088 T066 (FR-043): a roll the GM has cleared from the feed cannot be
/// rerolled, inside the window or not, and nothing is spent.
#[tokio::test]
async fn a_cleared_roll_is_not_rerolled() {
    let table = a_table().await;
    let first = table.check(table.player, Advantage::Normal).await;
    crate::graphql::mutations_roll::clear_world_rolls_impl(
        &table.state,
        table.gm,
        false,
        table.world,
    )
    .await
    .expect("the GM clears");
    table
        .refused(table.player, &first, "That roll was cleared.")
        .await;
}
