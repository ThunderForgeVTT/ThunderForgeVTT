//! Spec 046 T041 (FR-015, FR-016, FR-017, SC-008; ADR-102): linked tokens,
//! unlinked copies and unique NPCs.
//!
//! Placement is tested through `create_token_impl`, the resolver's own core,
//! so a default decided anywhere but the server would fail here. Damage is
//! tested through `combat::hit_points`, the one path hit points take.

use super::*;
use crate::combat::hit_points::{HitPointChangeKind, apply_hit_point_change_pg};
use crate::graphql::GraphQLCreateTokenInput;
use crate::graphql::mutations_tokens::create_token_impl;
use crate::test_support::pg::{
    TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;
use serde_json::json;

const SYSTEMS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems");

fn actor(is_npc: bool, is_unique: bool, actor_type: &str) -> PlacementActor {
    PlacementActor {
        world_id: Uuid::nil(),
        actor_type: actor_type.to_string(),
        is_npc,
        is_unique,
    }
}

// ---------------------------------------------------------------------------
// The rule, alone
// ---------------------------------------------------------------------------

#[test]
fn placement_defaults_follow_what_the_actor_is() {
    assert!(default_linked(Some(&actor(false, false, "character"))));
    assert!(!default_linked(Some(&actor(true, false, "npc"))));
    assert!(default_linked(Some(&actor(true, true, "npc"))));
    assert!(!default_linked(None));
    // A unique flag on a character changes nothing: characters are linked.
    assert!(default_linked(Some(&actor(false, true, "character"))));
}

#[test]
fn a_game_master_may_choose_otherwise_but_not_link_a_token_to_nothing() {
    let npc = actor(true, false, "npc");
    assert_eq!(
        placement_for(Some(&npc), Some(true)),
        Ok(Placement {
            linked: true,
            seeds_from_actor: false
        })
    );
    let pc = actor(false, false, "character");
    assert_eq!(
        placement_for(Some(&pc), Some(false)),
        Ok(Placement {
            linked: false,
            seeds_from_actor: true
        })
    );
    assert!(placement_for(None, Some(true)).is_err());
    assert_eq!(
        placement_for(None, None),
        Ok(Placement {
            linked: false,
            seeds_from_actor: false
        })
    );
}

#[test]
fn an_npc_token_is_typed_npc_even_when_its_actor_says_character() {
    // Real rows carry `actor_type = 'character'` with `is_npc = true`.
    assert_eq!(
        token_kind_for_actor(&actor(true, false, "character")),
        TokenKind::Npc
    );
    assert_eq!(
        token_kind_for_actor(&actor(false, false, "character")),
        TokenKind::Character
    );
    assert_eq!(
        token_kind_for_actor(&actor(true, false, "vehicle")),
        TokenKind::Vehicle
    );
    assert_eq!(
        token_kind_for_actor(&actor(false, false, "prop")),
        TokenKind::Object
    );
}

// ---------------------------------------------------------------------------
// Against the database
// ---------------------------------------------------------------------------

struct Table {
    gm: Uuid,
    player: Uuid,
    world_id: Uuid,
    scene_id: Uuid,
}

fn table(db: &mut TestDb) -> Table {
    let gm = insert_test_user(db);
    let player = insert_test_user(db);
    let world_id = insert_test_world(db, gm);
    insert_test_world_member(db, world_id, player, "Player");
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET game_system_id = 'dnd5e' WHERE id = $1",
                world_id
            )
            .execute(c)
            .await
            .expect("world system");
        })
    });
    let scene_id = insert_test_scene(db, world_id, gm);
    Table {
        gm,
        player,
        world_id,
        scene_id,
    }
}

/// A dnd5e actor with hit points.
fn creature(
    db: &mut TestDb,
    t: &Table,
    label: &str,
    is_npc: bool,
    resources: serde_json::Value,
) -> Uuid {
    let id = Uuid::now_v7();
    let (world_id, scene_id, gm) = (t.world_id, t.scene_id, t.gm);
    let label = label.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_actors
                     (origin, id, world_id, scene_id, actor_type, game_system_id, label,
                      created_by, owned_by, is_npc)
                 VALUES ($1, $2, $3, $4, $5, 'dnd5e', $6, $7, $7, $8)",
                crate::compendium::origin::ContentOrigin::Authored as _,
                id,
                world_id,
                scene_id,
                if is_npc { "npc" } else { "character" },
                label,
                gm,
                is_npc,
            )
            .execute(&mut *c)
            .await
            .expect("actor");
            sqlx::query!(
                "INSERT INTO world_actor_system_data
                     (actor_id, game_system_id, resource_data, created_by, updated_by)
                 VALUES ($1, 'dnd5e', $2, $3, $3)",
                id,
                resources,
                gm,
            )
            .execute(&mut *c)
            .await
            .expect("system data");
        })
    });
    id
}

fn input(t: &Table, actor_id: Option<Uuid>, linked: Option<bool>) -> GraphQLCreateTokenInput {
    GraphQLCreateTokenInput {
        token_id: None,
        scene_id: t.scene_id,
        level_id: None,
        actor_id,
        x: 0.0,
        y: 0.0,
        rotation: None,
        scale: None,
        metadata: None,
        token_type: None,
        linked,
    }
}

type Stored = (bool, Option<serde_json::Value>, String);

async fn place(state: &AppState, t: &Table, actor_id: Option<Uuid>, linked: Option<bool>) -> Uuid {
    create_token_impl(state, t.gm, false, input(t, actor_id, linked))
        .await
        .expect("placed")
        .id()
}

fn stored_token(db: &mut TestDb, token_id: Uuid) -> Stored {
    db.run(move |c| {
        Box::pin(async move {
            let row = sqlx::query!(
                "SELECT linked, system_data, token_type FROM tokens WHERE token_id = $1 LIMIT 1",
                token_id
            )
            .fetch_one(c)
            .await
            .expect("token");
            (row.linked, row.system_data, row.token_type)
        })
    })
}

fn actor_data(db: &mut TestDb, actor_id: Uuid) -> serde_json::Value {
    db.run(move |c| {
        Box::pin(async move {
            actor_resource_data(c, actor_id)
                .await
                .expect("read")
                .expect("present")
        })
    })
}

/// Damages `token_id` by `amount` as the Game Master, on a connection of its
/// own, and answers the hit points left.
fn damage(t: &Table, token_id: Uuid, amount: i32) -> i32 {
    let gm = t.gm;
    crate::test_support::db_sync(move |conn| {
        Box::pin(async move {
            apply_hit_point_change_pg(
                conn,
                SYSTEMS_DIR,
                token_id,
                HitPointChangeKind::Damage,
                amount,
                gm,
            )
            .await
            .expect("applied")
            .after
            .current
        })
    })
}

fn count_events(db: &mut TestDb, world_id: Uuid, code: i32) -> i64 {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "n!" FROM world_events
                   WHERE world_id = $1 AND event_code = $2"#,
                world_id,
                code
            )
            .fetch_one(c)
            .await
            .expect("count")
        })
    })
}

#[tokio::test]
async fn placement_defaults_for_character_npc_unique_npc_and_actorless() {
    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let (aria, goblin, boblin) = {
        let mut db = test_db();
        let aria = creature(
            &mut db,
            &t,
            "Aria",
            false,
            json!({ "current_hp": 12, "max_hp": 12 }),
        );
        let goblin = creature(
            &mut db,
            &t,
            "Goblin",
            true,
            json!({ "current_hp": 7, "max_hp": 7 }),
        );
        let boblin = creature(
            &mut db,
            &t,
            "Boblin",
            true,
            json!({ "current_hp": 9, "max_hp": 9 }),
        );
        (aria, goblin, boblin)
    };
    set_actor_unique_impl(&state, t.gm, false, boblin, true)
        .await
        .expect("a Game Master marks Boblin unique");

    let aria_token = place(&state, &t, Some(aria), None).await;
    let goblin_token = place(&state, &t, Some(goblin), None).await;
    let boblin_token = place(&state, &t, Some(boblin), None).await;
    let marker = place(&state, &t, None, None).await;

    let mut db = test_db();
    assert_eq!(
        stored_token(&mut db, aria_token),
        (true, None, "character".into())
    );
    assert_eq!(
        stored_token(&mut db, goblin_token),
        (
            false,
            Some(json!({ "current_hp": 7, "max_hp": 7 })),
            "npc".into()
        ),
        "an NPC's token is a copy, seeded from the NPC, and typed npc"
    );
    assert_eq!(
        stored_token(&mut db, boblin_token),
        (true, None, "npc".into()),
        "a unique NPC's token is linked"
    );
    assert_eq!(
        stored_token(&mut db, marker),
        (false, None, "character".into())
    );
}

#[tokio::test]
async fn a_token_with_no_actor_cannot_be_placed_linked_nor_one_from_another_world() {
    let state = test_app_state();
    let (t, stranger) = {
        let mut db = test_db();
        let t = table(&mut db);
        let elsewhere = table(&mut db);
        let stranger = creature(
            &mut db,
            &elsewhere,
            "Elsewhere",
            true,
            json!({ "max_hp": 3 }),
        );
        (t, stranger)
    };
    assert!(
        create_token_impl(&state, t.gm, false, input(&t, None, Some(true)))
            .await
            .is_err()
    );
    assert!(
        create_token_impl(&state, t.gm, false, input(&t, Some(stranger), None))
            .await
            .is_err(),
        "an actor from another world is not copied onto this board"
    );
}

/// A client that shows a token before the server answers names it, so the
/// stored row is that token and not a second one. Naming it twice is refused.
#[tokio::test]
async fn a_client_minted_id_is_the_stored_id_and_cannot_be_reused() {
    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let minted = Uuid::now_v7();
    let named = GraphQLCreateTokenInput {
        token_id: Some(minted),
        ..input(&t, None, None)
    };
    let created = create_token_impl(&state, t.gm, false, named.clone())
        .await
        .expect("placed");
    assert_eq!(created.id(), minted);
    let again = create_token_impl(&state, t.gm, false, named)
        .await
        .expect_err("an id in use is refused");
    assert_eq!(again.message, "A token with that id already exists");
}

/// SC-008: copies of one NPC take damage separately, and none of it reaches
/// the NPC.
#[tokio::test]
async fn damage_to_a_copy_changes_that_copy_alone_and_is_announced_as_a_token_change() {
    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let goblin = {
        let mut db = test_db();
        creature(
            &mut db,
            &t,
            "Goblin",
            true,
            json!({ "current_hp": 7, "max_hp": 7 }),
        )
    };
    let a = place(&state, &t, Some(goblin), None).await;
    let b = place(&state, &t, Some(goblin), None).await;

    let mut db = test_db();
    let before_events = count_events(&mut db, t.world_id, EVENT_CODE_ACTOR_SHEET_CHANGED);

    assert_eq!(damage(&t, a, 5), 2);
    assert_eq!(
        stored_token(&mut db, a).1,
        Some(json!({ "current_hp": 2, "max_hp": 7 }))
    );
    assert_eq!(
        stored_token(&mut db, b).1,
        Some(json!({ "current_hp": 7, "max_hp": 7 }))
    );
    assert_eq!(actor_data(&mut db, goblin)["current_hp"], json!(7));

    let world_id = t.world_id;
    let token_event = db
        .run(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT token_event FROM world_events
                     WHERE world_id = $1 AND event_code = $2
                     ORDER BY id DESC LIMIT 1",
                    world_id,
                    EVENT_CODE_TOKEN_CHANGED
                )
                .fetch_one(c)
                .await
                .expect("event 14")
            })
        })
        .expect("payload");
    assert_eq!(token_event["token_id"], json!(a));
    let after_events = count_events(&mut db, t.world_id, EVENT_CODE_ACTOR_SHEET_CHANGED);
    assert_eq!(
        before_events, after_events,
        "a copy's hit is not a sheet change"
    );
}

#[tokio::test]
async fn damage_to_a_linked_token_changes_its_actors_sheet() {
    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let aria = {
        let mut db = test_db();
        creature(
            &mut db,
            &t,
            "Aria",
            false,
            json!({ "current_hp": 12, "max_hp": 12 }),
        )
    };
    let token = place(&state, &t, Some(aria), None).await;
    let mut db = test_db();
    assert_eq!(damage(&t, token, 4), 8);
    assert_eq!(actor_data(&mut db, aria)["current_hp"], json!(8));
    assert_eq!(stored_token(&mut db, token).1, None);
}

/// The risk Phase 3 named: a copy's zero must never fall back to the actor.
/// Three combatants share the goblin NPC — two copies and one with no token.
/// One copy dropping marks out that copy and nobody else.
#[tokio::test]
async fn a_copy_at_zero_marks_out_its_own_combatant_and_no_other_sharing_its_npc() {
    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let goblin = {
        let mut db = test_db();
        creature(
            &mut db,
            &t,
            "Goblin",
            true,
            json!({ "current_hp": 7, "max_hp": 7 }),
        )
    };
    let a = place(&state, &t, Some(goblin), None).await;
    let b = place(&state, &t, Some(goblin), None).await;

    let mut db = test_db();
    let combat_id = Uuid::now_v7();
    let (world_id, scene_id, gm) = (t.world_id, t.scene_id, t.gm);
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_combats (id, world_id, scene_id, created_by)
                 VALUES ($1, $2, $3, $4)",
                combat_id,
                world_id,
                Some(scene_id),
                gm,
            )
            .execute(c)
            .await
            .expect("combat");
        })
    });
    let mut combatant = |token_id: Option<Uuid>, label: &str| {
        let id = Uuid::now_v7();
        let label = label.to_owned();
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_combatants
                         (id, combat_id, actor_id, token_id, label, initiative, tiebreak, is_npc)
                     VALUES ($1, $2, $3, $4, $5, 10, 0, true)",
                    id,
                    combat_id,
                    Some(goblin),
                    token_id,
                    label,
                )
                .execute(c)
                .await
                .expect("combatant");
            })
        });
        id
    };
    let ca = combatant(Some(a), "Goblin A");
    let cb = combatant(Some(b), "Goblin B");
    let tokenless = combatant(None, "Goblin (no token)");

    assert_eq!(damage(&t, a, 7), 0);

    let active = |db: &mut TestDb, id: Uuid| -> bool {
        db.run(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT active FROM world_combatants WHERE id = $1 LIMIT 1",
                    id
                )
                .fetch_one(c)
                .await
                .expect("combatant")
            })
        })
    };
    assert!(!active(&mut db, ca), "goblin A is out");
    assert!(active(&mut db, cb), "goblin B is still in");
    assert!(
        active(&mut db, tokenless),
        "a tokenless combatant sharing the NPC is not the copy that dropped"
    );
}

#[tokio::test]
async fn relinking_discards_the_copy_and_unlinking_seeds_one() {
    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let goblin = {
        let mut db = test_db();
        creature(
            &mut db,
            &t,
            "Goblin",
            true,
            json!({ "current_hp": 7, "max_hp": 7 }),
        )
    };
    let a = place(&state, &t, Some(goblin), None).await;
    damage(&t, a, 5);

    // Unlinking what is already a copy changes nothing — above all, it does
    // not re-seed and quietly heal it.
    set_token_link_impl(&state, t.gm, false, a, false)
        .await
        .expect("no-op");
    {
        let mut db = test_db();
        assert_eq!(stored_token(&mut db, a).1.unwrap()["current_hp"], json!(2));
    }

    set_token_link_impl(&state, t.gm, false, a, true)
        .await
        .expect("relinked");
    {
        let mut db = test_db();
        assert!(stored_token(&mut db, a).0);
        assert_eq!(
            stored_token(&mut db, a).1,
            None,
            "the copy's record is gone"
        );
        // Its hit points are now the NPC's, and damage lands there.
        assert_eq!(damage(&t, a, 1), 6);
        assert_eq!(actor_data(&mut db, goblin)["current_hp"], json!(6));
    }

    set_token_link_impl(&state, t.gm, false, a, false)
        .await
        .expect("unlinked");
    let mut db = test_db();
    assert_eq!(
        stored_token(&mut db, a).1,
        Some(json!({ "current_hp": 6, "max_hp": 7 })),
        "unlinking starts the copy from the actor as it stands"
    );
}

#[tokio::test]
async fn a_player_may_neither_relink_a_token_nor_mark_an_npc_unique() {
    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let goblin = {
        let mut db = test_db();
        creature(
            &mut db,
            &t,
            "Goblin",
            true,
            json!({ "current_hp": 7, "max_hp": 7 }),
        )
    };
    let a = place(&state, &t, Some(goblin), None).await;

    let refused = set_token_link_impl(&state, t.player, false, a, true)
        .await
        .expect_err("refused");
    assert!(
        refused.message.contains("Game Master"),
        "{}",
        refused.message
    );
    let refused = set_actor_unique_impl(&state, t.player, false, goblin, true)
        .await
        .expect_err("refused");
    assert!(
        refused.message.contains("Game Master"),
        "{}",
        refused.message
    );

    let mut db = test_db();
    assert!(!stored_token(&mut db, a).0);
    let unique = db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT is_unique FROM world_actors WHERE id = $1 LIMIT 1",
                goblin
            )
            .fetch_one(c)
            .await
            .expect("actor")
        })
    });
    assert!(!unique);
}

/// T040 (research R7's known gap): a claimed character arrives as its
/// player's token, not the Game Master's.
#[tokio::test]
async fn a_claimed_character_arrives_owned_by_the_player_who_claimed_it() {
    use crate::graphql::mutations_party::{BringPartyToSceneInput, bring_party_to_scene_impl};

    let state = test_app_state();
    let t = {
        let mut db = test_db();
        table(&mut db)
    };
    let aria = {
        let mut db = test_db();
        let aria = creature(
            &mut db,
            &t,
            "Aria",
            false,
            json!({ "current_hp": 12, "max_hp": 12 }),
        );
        let (world_id, player) = (t.world_id, t.player);
        db.run(move |c| {
            Box::pin(async move {
                let member_id = sqlx::query_scalar!(
                    "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
                    world_id,
                    player
                )
                .fetch_one(&mut *c)
                .await
                .expect("member");
                sqlx::query!(
                    "INSERT INTO world_actor_claims (id, actor_id, world_member_id)
                     VALUES ($1, $2, $3)",
                    Uuid::now_v7(),
                    aria,
                    member_id,
                )
                .execute(&mut *c)
                .await
                .expect("claim");
            })
        });
        aria
    };

    bring_party_to_scene_impl(
        &state,
        t.gm,
        false,
        BringPartyToSceneInput {
            scene_id: t.scene_id,
            actor_ids: Some(vec![aria]),
        },
    )
    .await
    .expect("the party arrives");

    let mut db = test_db();
    let scene_id = t.scene_id;
    let (owner, linked) = db.run(move |c| {
        Box::pin(async move {
            let row = sqlx::query!(
                "SELECT owner_user_id, linked FROM tokens
                 WHERE scene_id = $1 AND actor_id = $2 LIMIT 1",
                scene_id,
                aria
            )
            .fetch_one(c)
            .await
            .expect("token");
            (row.owner_user_id, row.linked)
        })
    });
    assert_eq!(owner, Some(t.player));
    assert!(linked);
}
