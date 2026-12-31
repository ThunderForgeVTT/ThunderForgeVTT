//! Every row of `convertActor`'s contract (spec 132), and the race the row
//! lock is there for: a claim and a conversion of one actor.

use super::*;
use crate::graphql::mutations_actor_claims::{
    claim_actor_impl, set_actor_availability_impl, set_player_character_binding_impl,
    unclaim_actor_impl,
};
use crate::graphql::mutations_actors::{UpdateActorInput, update_actor_impl};
use crate::test_support::pg::{
    TestDb, insert_test_item, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::{pool_of_one, test_app_state};
use crate::world_events::{EVENT_CODE_ACTOR_ACCESS_CHANGED, EVENT_CODE_ACTOR_SHEET_CHANGED};

struct Table {
    state: AppState,
    gm: Uuid,
    world: Uuid,
    scene: Uuid,
    player: Uuid,
    member: Uuid,
}

async fn a_table() -> Table {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");
    let member = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
        world,
        player
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    Table {
        state,
        gm,
        world,
        scene,
        player,
        member,
    }
}

impl Table {
    /// An actor of a kind, offered or not, last changed a day ago.
    async fn actor(&self, actor_type: &str, offered: bool) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_actors
                 (origin, id, world_id, scene_id, actor_type, game_system_id, label, description,
                  created_by, owned_by, is_public, is_npc, available_for_claim,
                  visible_to_players, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $10, 'Aria', 'Reads the stars', $6, $6, false,
                     $7, $8, true, $9, $9)",
            ContentOrigin::Authored as ContentOrigin,
            id,
            self.world,
            self.scene,
            actor_type,
            self.gm,
            actor_type == "npc",
            offered,
            chrono::Utc::now().naive_utc() - chrono::Duration::days(1),
            // Only people have a game system; the database checks it.
            matches!(actor_type, "character" | "npc").then_some("generic"),
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        id
    }

    async fn convert(&self, actor: Uuid, is_npc: bool) -> GraphQLResult<WorldActor> {
        convert_actor_impl(&self.state, self.gm, false, actor, is_npc).await
    }

    async fn stored(&self, actor: Uuid) -> WorldActor {
        let mut conn = self.state.pg.acquire().await.unwrap();
        lock_actor(&mut conn, actor).await.unwrap()
    }

    async fn is_held(&self, actor: Uuid) -> bool {
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_actor_claims WHERE actor_id = $1) AS "n!""#,
            actor
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap()
    }

    async fn event_codes(&self) -> Vec<i32> {
        sqlx::query_scalar!(
            "SELECT event_code FROM world_events WHERE world_id = $1 ORDER BY id",
            self.world
        )
        .fetch_all(&self.state.pg)
        .await
        .unwrap()
    }

    /// The actor and everything that hangs on it, without the columns a
    /// conversion is meant to change.
    async fn everything_else(&self, actor: Uuid) -> serde_json::Value {
        sqlx::query_scalar!(
            r#"SELECT jsonb_build_object(
                 'actor', (SELECT to_jsonb(a) - '{is_npc,actor_type,visible_to_players,available_for_claim,updated_at}'::text[]
                           FROM world_actors a WHERE a.id = $1),
                 'sheet', (SELECT jsonb_agg(to_jsonb(s)) FROM world_actor_system_data s WHERE s.actor_id = $1),
                 'inventory', (SELECT jsonb_agg(to_jsonb(i)) FROM world_actor_inventory i WHERE i.actor_id = $1),
                 'images', (SELECT jsonb_agg(to_jsonb(i)) FROM world_actor_images i WHERE i.actor_id = $1),
                 'permissions', (SELECT jsonb_agg(to_jsonb(p)) FROM world_actor_permissions p WHERE p.actor_id = $1)
               ) AS "it!""#,
            actor
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap()
    }
}

fn refusal<T>(result: GraphQLResult<T>) -> String {
    match result {
        Ok(_) => panic!("this should have been refused"),
        Err(e) => e.message,
    }
}

#[tokio::test]
async fn an_unassigned_character_becomes_a_hidden_npc_nobody_is_offered() {
    let t = a_table().await;
    let actor = t.actor("character", true).await;
    let before = t.stored(actor).await.updated_at;

    let npc = t.convert(actor, true).await.unwrap();

    assert!(npc.is_npc);
    assert_eq!(npc.actor_type, "npc");
    assert!(!npc.visible_to_players);
    assert!(!npc.available_for_claim);
    assert!(npc.updated_at > before);
}

#[tokio::test]
async fn an_npc_becomes_a_character_players_can_pick_right_away() {
    let t = a_table().await;
    let actor = t.actor("npc", false).await;

    let character = t.convert(actor, false).await.unwrap();

    assert!(!character.is_npc);
    assert_eq!(character.actor_type, "character");
    assert!(character.available_for_claim);
    claim_actor_impl(&t.state, t.player, t.world, actor)
        .await
        .expect("a player may take it at once");
}

#[tokio::test]
async fn a_played_character_is_refused_until_its_player_is_freed() {
    let t = a_table().await;
    let actor = t.actor("character", true).await;
    claim_actor_impl(&t.state, t.player, t.world, actor)
        .await
        .unwrap();

    assert_eq!(
        refusal(t.convert(actor, true).await),
        "This character belongs to a player. Free it from its player first, then turn it into an NPC."
    );
    assert!(!t.stored(actor).await.is_npc);

    unclaim_actor_impl(&t.state, t.gm, false, actor, None)
        .await
        .unwrap();
    assert!(t.convert(actor, true).await.unwrap().is_npc);
}

/// An NPC a player holds, from before NPCs were refused: it becomes a
/// character, still theirs, and is not offered to anybody else.
#[tokio::test]
async fn an_npc_somebody_already_holds_stays_theirs() {
    let t = a_table().await;
    let actor = t.actor("npc", false).await;
    sqlx::query!(
        "INSERT INTO world_actor_claims (actor_id, world_member_id) VALUES ($1, $2)",
        actor,
        t.member
    )
    .execute(&t.state.pg)
    .await
    .unwrap();

    let character = t.convert(actor, false).await.unwrap();

    assert!(!character.is_npc);
    assert!(!character.available_for_claim);
    assert!(t.is_held(actor).await);
}

#[tokio::test]
async fn only_the_game_master_converts_and_a_hidden_npc_stays_unknown() {
    let t = a_table().await;
    let character = t.actor("character", true).await;
    let hidden = t.actor("character", false).await;
    t.convert(hidden, true).await.unwrap();
    let stranger = insert_test_user(&mut test_db());
    let ask = |who, actor, is_npc| convert_actor_impl(&t.state, who, false, actor, is_npc);

    assert_eq!(
        refusal(ask(t.player, character, true).await),
        "Only the Game Master can turn a character into an NPC or back"
    );
    let unknown = refusal(ask(t.player, Uuid::now_v7(), false).await);
    assert_eq!(unknown, "Actor not found");
    assert_eq!(refusal(ask(t.player, hidden, false).await), unknown);
    assert!(ask(stranger, character, true).await.is_err());
    assert_eq!(refusal(ask(t.gm, Uuid::now_v7(), false).await), unknown);
    assert!(!t.stored(character).await.is_npc);
    assert!(t.stored(hidden).await.is_npc);
}

#[tokio::test]
async fn paused_play_refuses_a_conversion() {
    let t = a_table().await;
    let actor = t.actor("character", true).await;
    sqlx::query!(
        "INSERT INTO world_play_pauses
           (id, world_id, world_name, paused_by, paused_by_name, grounds, created_by, updated_by)
         VALUES ($1, $2, 'A World', $3, 'operator', 'Spec 132 test pause', $3, $3)",
        Uuid::now_v7(),
        t.world,
        t.gm,
    )
    .execute(&t.state.pg)
    .await
    .unwrap();

    refusal(t.convert(actor, true).await);
    assert!(!t.stored(actor).await.is_npc);
}

#[tokio::test]
async fn props_and_hazards_are_not_people() {
    let t = a_table().await;
    let prop = t.actor("prop", false).await;
    for is_npc in [true, false] {
        assert_eq!(
            refusal(t.convert(prop, is_npc).await),
            "Only characters and NPCs can be converted"
        );
    }
}

#[tokio::test]
async fn asking_for_the_kind_it_already_is_changes_nothing_and_says_nothing() {
    let t = a_table().await;
    let actor = t.actor("character", false).await;
    let before = t.stored(actor).await.updated_at;

    let same = t.convert(actor, false).await.unwrap();

    assert_eq!(same.updated_at, before);
    assert!(!same.available_for_claim);
    assert!(t.event_codes().await.is_empty());
}

#[tokio::test]
async fn a_conversion_tells_every_open_page_with_ids_only() {
    let t = a_table().await;
    let actor = t.actor("character", true).await;
    t.convert(actor, true).await.unwrap();

    let codes = t.event_codes().await;
    assert!(codes.contains(&EVENT_CODE_ACTOR_SHEET_CHANGED), "{codes:?}");
    assert!(
        codes.contains(&EVENT_CODE_ACTOR_ACCESS_CHANGED),
        "{codes:?}"
    );
    let payloads = sqlx::query_scalar!(
        "SELECT token_event::text FROM world_events WHERE world_id = $1",
        t.world
    )
    .fetch_all(&t.state.pg)
    .await
    .unwrap();
    for payload in payloads.into_iter().flatten() {
        assert!(!payload.contains("Aria"), "{payload}");
    }
}

#[tokio::test]
async fn nothing_else_about_the_actor_changes_either_way() {
    let t = a_table().await;
    let actor = t.actor("character", true).await;
    let item = insert_test_item(&mut test_db(), t.world, t.gm);
    sqlx::query!(
        "INSERT INTO world_actor_system_data
             (actor_id, game_system_id, ability_data, trait_data, created_by, updated_by)
         VALUES ($1, 'generic', '{\"str\": 12}', '{\"class\": \"Wizard\"}', $2, $2)",
        actor,
        t.gm
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_actor_inventory (actor_id, item_id, item_name_snapshot, quantity)
         VALUES ($1, $2, 'Rope', 3)",
        actor,
        item
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_actor_images (actor_id, role, asset_id, created_by, updated_by)
         VALUES ($1, 'portrait', $2, $3, $3)",
        actor,
        Uuid::now_v7(),
        t.gm
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, granted_by_claim)
         VALUES ($1, $2, $3, 'Editor', false)",
        Uuid::now_v7(),
        actor,
        t.player
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    let before = t.everything_else(actor).await;
    for part in ["sheet", "inventory", "images", "permissions"] {
        assert!(before[part].is_array(), "the fixture has no {part}");
    }

    t.convert(actor, true).await.unwrap();
    assert_eq!(t.everything_else(actor).await, before);
    t.convert(actor, false).await.unwrap();
    assert_eq!(t.everything_else(actor).await, before);
}

fn edit(actor_id: Uuid, is_npc: Option<bool>, actor_type: Option<&str>) -> UpdateActorInput {
    UpdateActorInput {
        actor_id,
        label: Some("Aria the Bold".to_owned()),
        is_npc,
        actor_type: actor_type.map(str::to_owned),
        description: None,
    }
}

#[tokio::test]
async fn update_actor_changes_the_kind_by_the_same_rules() {
    let t = a_table().await;
    let actor = t.actor("character", true).await;

    let npc = update_actor_impl(&t.state, t.gm, false, edit(actor, Some(true), Some("npc")))
        .await
        .unwrap();
    assert!(npc.is_npc && !npc.visible_to_players && !npc.available_for_claim);
    assert_eq!(
        (npc.label.as_str(), npc.actor_type.as_str()),
        ("Aria the Bold", "npc")
    );
    assert!(
        t.event_codes()
            .await
            .contains(&EVENT_CODE_ACTOR_ACCESS_CHANGED)
    );

    t.convert(actor, false).await.unwrap();
    claim_actor_impl(&t.state, t.player, t.world, actor)
        .await
        .unwrap();
    let held = update_actor_impl(&t.state, t.gm, false, edit(actor, Some(true), None)).await;
    assert!(refusal(held).starts_with("This character belongs to a player."));
    // Its player edits it, and may not change what it is.
    let by_player =
        update_actor_impl(&t.state, t.player, false, edit(actor, Some(true), None)).await;
    assert_eq!(refusal(by_player), ONLY_THE_GAME_MASTER);
    update_actor_impl(&t.state, t.player, false, edit(actor, Some(false), None))
        .await
        .expect("saying what it already is changes nothing");
}

#[tokio::test]
async fn claims_and_offers_count_as_a_change_to_the_actor() {
    let t = a_table().await;
    let actor = t.actor("character", false).await;
    let mut last = t.stored(actor).await.updated_at;

    set_actor_availability_impl(&t.state, t.gm, false, actor, true)
        .await
        .unwrap();
    for step in 0..4 {
        let now = t.stored(actor).await.updated_at;
        assert!(now > last, "step {step} did not count as a change");
        last = now;
        match step {
            0 => {
                claim_actor_impl(&t.state, t.player, t.world, actor)
                    .await
                    .unwrap();
            }
            1 => {
                unclaim_actor_impl(&t.state, t.gm, false, actor, None)
                    .await
                    .unwrap();
            }
            _ => {
                let to = (step == 2).then_some(actor);
                set_player_character_binding_impl(&t.state, t.gm, false, t.world, t.member, to)
                    .await
                    .unwrap();
            }
        }
    }
}

#[tokio::test]
async fn a_conversion_finishes_on_a_pool_of_one_connection() {
    let mut t = a_table().await;
    let actor = t.actor("character", true).await;
    t.state.pg = pool_of_one();
    t.convert(actor, true).await.unwrap();
    update_actor_impl(&t.state, t.gm, false, edit(actor, Some(false), None))
        .await
        .unwrap();
    set_actor_availability_impl(&t.state, t.gm, false, actor, true)
        .await
        .unwrap();
}

/// 100 times over, a conversion to NPC meets a player taking the character,
/// or the Game Master giving it to them. One of the two happens; an NPC
/// somebody plays never does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_claim_and_a_conversion_never_both_happen() {
    let t = a_table().await;
    let (mut converted, mut taken) = (0, 0);
    for round in 0..100 {
        let actor = t.actor("character", true).await;
        let (state, gm, world, player, member) =
            (t.state.clone(), t.gm, t.world, t.player, t.member);
        let take = tokio::spawn(async move {
            if round % 2 == 0 {
                claim_actor_impl(&state, player, world, actor).await.is_ok()
            } else {
                set_player_character_binding_impl(&state, gm, false, world, member, Some(actor))
                    .await
                    .is_ok()
            }
        });
        let state = t.state.clone();
        let convert = tokio::spawn(async move {
            // Shifts who arrives first from round to round.
            tokio::time::sleep(std::time::Duration::from_micros(round * 60)).await;
            convert_actor_impl(&state, gm, false, actor, true)
                .await
                .is_ok()
        });
        let (take, convert) = (take.await.unwrap(), convert.await.unwrap());

        let held = t.is_held(actor).await;
        let is_npc = t.stored(actor).await.is_npc;
        assert!(!(held && is_npc), "round {round}: an NPC somebody plays");
        assert_eq!((take, convert), (held, is_npc), "round {round}");
        assert!(take ^ convert, "round {round}: exactly one happens");
        converted += u32::from(convert);
        taken += u32::from(take);
        if held {
            unclaim_actor_impl(&t.state, t.gm, false, actor, None)
                .await
                .unwrap();
        }
    }
    println!("{converted} converted, {taken} taken");
}

/// Two players swapping characters lock the same two rows. In one order,
/// so neither waits on the other for ever.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_players_swapping_characters_do_not_deadlock() {
    let t = a_table().await;
    let mut db: TestDb = test_db();
    let other = insert_test_user(&mut db);
    insert_test_world_member(&mut db, t.world, other, "Player");
    let other_member = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
        t.world,
        other
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap();
    let (a, b) = (
        t.actor("character", true).await,
        t.actor("character", true).await,
    );
    let bind = |member, actor| {
        let state = t.state.clone();
        let (gm, world) = (t.gm, t.world);
        tokio::spawn(async move {
            set_player_character_binding_impl(&state, gm, false, world, member, actor)
                .await
                .map(|_| ())
        })
    };
    for _ in 0..20 {
        for (member, actor) in [
            (t.member, None),
            (other_member, None),
            (t.member, Some(a)),
            (other_member, Some(b)),
        ] {
            bind(member, actor).await.unwrap().unwrap();
        }
        let (x, y) = tokio::join!(bind(t.member, Some(b)), bind(other_member, Some(a)));
        for result in [x.unwrap(), y.unwrap()] {
            if let Err(e) = result {
                assert!(!e.message.contains("deadlock"), "{}", e.message);
            }
        }
    }
}
