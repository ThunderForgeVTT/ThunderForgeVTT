//! Spec 046 T026: C1, the turn check.
//!
//! The offline replay path is proved beside the rest of reconcile's rules, in
//! `graphql/mutations_reconcile_tests.rs`
//! (`a_queued_move_on_somebody_elses_turn_is_refused_and_says_whose`), where
//! `apply_one` can be reached.

use super::*;
use crate::test_support::pg::test_db;
use crate::test_support::test_app_state;

pub(crate) struct Fight {
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub gm: Uuid,
    pub player: Uuid,
    pub hero: Uuid,
    pub ogre: Uuid,
    pub bystander: Uuid,
    pub combat_id: Uuid,
    pub hero_combatant: Uuid,
    pub ogre_combatant: Uuid,
}

/// The fight, on a [`TestDb`]: what tests here and in other areas set up
/// with.
///
/// [`TestDb`]: crate::test_support::pg::TestDb
pub(crate) mod pg {
    use uuid::Uuid;

    use super::Fight;
    use crate::test_support::pg::{
        TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    };

    fn token(db: &mut TestDb, scene_id: Uuid, owner: Option<Uuid>) -> Uuid {
        db.run(move |c| {
            Box::pin(async move {
                let id = Uuid::now_v7();
                let now = chrono::Utc::now().naive_utc();
                sqlx::query!(
                    "INSERT INTO tokens (token_id, scene_id, x, y, owner_user_id, created_at, updated_at)
                     VALUES ($1, $2, 0, 0, $3, $4, $4)",
                    id,
                    scene_id,
                    owner,
                    now,
                )
                .execute(c)
                .await
                .expect("insert token");
                id
            })
        })
    }

    fn combatant(
        db: &mut TestDb,
        combat_id: Uuid,
        token_id: Uuid,
        label: &str,
        initiative: i32,
    ) -> Uuid {
        let label = label.to_owned();
        db.run(move |c| {
            Box::pin(async move {
                let id = Uuid::now_v7();
                sqlx::query!(
                    "INSERT INTO world_combatants
                         (id, combat_id, actor_id, token_id, label, initiative, tiebreak, is_npc)
                     VALUES ($1, $2, NULL, $3, $4, $5, 0, false)",
                    id,
                    combat_id,
                    token_id,
                    label,
                    initiative,
                )
                .execute(c)
                .await
                .expect("insert combatant");
                id
            })
        })
    }

    /// A Game Master, a player with a hero, an ogre, and a bystander token the
    /// player also owns that is not in the fight. The ogre's turn.
    pub(crate) fn fight(db: &mut TestDb) -> Fight {
        let gm = insert_test_user(db);
        let player = insert_test_user(db);
        let world_id = insert_test_world(db, gm);
        insert_test_world_member(db, world_id, player, "Player");
        let scene_id = insert_test_scene(db, world_id, gm);
        let hero = token(db, scene_id, Some(player));
        let ogre = token(db, scene_id, None);
        let bystander = token(db, scene_id, Some(player));

        let combat_id = Uuid::now_v7();
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_combats (id, world_id, scene_id, created_by)
                     VALUES ($1, $2, $3, $4)",
                    combat_id,
                    world_id,
                    scene_id,
                    gm,
                )
                .execute(c)
                .await
                .expect("start combat");
            })
        });
        let hero_combatant = combatant(db, combat_id, hero, "Aria", 10);
        let ogre_combatant = combatant(db, combat_id, ogre, "Ogre", 15);
        set_turn(db, combat_id, ogre_combatant);

        Fight {
            world_id,
            scene_id,
            gm,
            player,
            hero,
            ogre,
            bystander,
            combat_id,
            hero_combatant,
            ogre_combatant,
        }
    }

    /// Makes `combatant`'s the turn in `combat_id`.
    pub(crate) fn set_turn(db: &mut TestDb, combat_id: Uuid, combatant: Uuid) {
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "UPDATE world_combats SET active_combatant_id = $2 WHERE id = $1",
                    combat_id,
                    combatant,
                )
                .execute(c)
                .await
                .expect("set turn");
            })
        });
    }
}

async fn check(f_scene: Uuid, token: Uuid, user: Uuid) -> TurnCheck {
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("conn");
    turn_check_pg(&mut conn, f_scene, token, user, false)
        .await
        .expect("checked")
}

#[tokio::test]
async fn a_player_is_refused_on_somebody_elses_turn_and_told_whose() {
    let mut db = test_db();
    let f = pg::fight(&mut db);

    let check = check(f.scene_id, f.hero, f.player).await;
    assert!(!check.allowed);
    assert_eq!(check.active_label.as_deref(), Some("Ogre"));
    assert_eq!(check.refusal().as_deref(), Some("It is Ogre's turn"));
}

#[tokio::test]
async fn a_player_is_allowed_on_their_own_turn() {
    let mut db = test_db();
    let f = pg::fight(&mut db);
    pg::set_turn(&mut db, f.combat_id, f.hero_combatant);

    let check = check(f.scene_id, f.hero, f.player).await;
    assert!(check.allowed);
    assert_eq!(check.refusal(), None);
}

#[tokio::test]
async fn a_game_master_is_never_refused() {
    let mut db = test_db();
    let f = pg::fight(&mut db);
    pg::set_turn(&mut db, f.combat_id, f.ogre_combatant);

    // Moving the hero on the ogre's turn, as the world's owner.
    assert!(check(f.scene_id, f.hero, f.gm).await.allowed);
    // And a Game Master who is a member rather than the owner.
    let second_gm = crate::test_support::pg::insert_test_user(&mut db);
    crate::test_support::pg::insert_test_world_member(&mut db, f.world_id, second_gm, "GM");
    assert!(check(f.scene_id, f.hero, second_gm).await.allowed);
}

#[tokio::test]
async fn a_token_that_is_not_in_the_fight_moves_freely() {
    let mut db = test_db();
    let f = pg::fight(&mut db);

    let check = check(f.scene_id, f.bystander, f.player).await;
    assert!(check.allowed);
}

#[tokio::test]
async fn a_hidden_name_is_unknown_in_the_refusal() {
    let mut db = test_db();
    let f = pg::fight(&mut db);
    let state = test_app_state();
    sqlx::query!(
        "UPDATE tokens SET name_visible_to_players = false WHERE token_id = $1",
        f.ogre
    )
    .execute(&state.pg)
    .await
    .expect("hide name");

    let check = check(f.scene_id, f.hero, f.player).await;
    assert_eq!(check.refusal().as_deref(), Some("It is Unknown's turn"));
}

#[tokio::test]
async fn no_turn_taken_yet_and_no_combat_hold_nobody() {
    let mut db = test_db();
    let f = pg::fight(&mut db);
    let state = test_app_state();

    sqlx::query!(
        "UPDATE world_combats SET active_combatant_id = NULL WHERE id = $1",
        f.combat_id
    )
    .execute(&state.pg)
    .await
    .expect("clear turn");
    assert!(
        check(f.scene_id, f.hero, f.player).await.allowed,
        "a combat nobody has started the turns of holds nobody"
    );

    pg::set_turn(&mut db, f.combat_id, f.ogre_combatant);
    sqlx::query!(
        "UPDATE world_combats SET ended_at = $2 WHERE id = $1",
        f.combat_id,
        chrono::Utc::now().naive_utc(),
    )
    .execute(&state.pg)
    .await
    .expect("end combat");
    assert!(
        check(f.scene_id, f.hero, f.player).await.allowed,
        "an ended combat holds nobody"
    );
}
