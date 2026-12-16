//! What `worldStatistics` counts, and what it refuses to tell a player.
//!
//! Driven through the real schema rather than the sync function alone, for
//! the reason `play_pause_tests` gives: what a player may ask for is a
//! property of the schema, and a test that calls the function directly proves
//! the arithmetic while leaving the gate untested.

use async_graphql::Request;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::test_support::pg::{
    TestDb, insert_test_actor, insert_test_scene_named, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

const QUERY: &str = r#"
    query Stats($worldId: UUID!) {
        worldStatistics(worldId: $worldId) {
            scenes
            members
            membersWithCharacter
            characters
            npcs
            tokens
            activeEncounter { round combatants }
        }
    }
"#;

fn schema(state: crate::state::AppState) -> crate::graphql::AppSchema {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state)
    .finish()
}

fn as_user(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "User".to_string(),
        disabled: false,
    }
}

async fn ask(
    schema: &crate::graphql::AppSchema,
    who: AuthenticatedUser,
    world_id: Uuid,
) -> async_graphql::Response {
    schema
        .execute(
            Request::new(QUERY)
                .variables(async_graphql::Variables::from_json(serde_json::json!({
                    "worldId": world_id,
                })))
                .data(who),
        )
        .await
}

fn data(response: async_graphql::Response) -> Value {
    assert!(
        response.errors.is_empty(),
        "unexpected errors: {:?}",
        response.errors
    );
    response.data.into_json().expect("response data as JSON")
}

/// Two scenes: one players may open and one they may not.
///
/// Both are set explicitly. `scenes.hidden` defaults to **true** (spec 022:
/// a world's auto-created scene starts hidden), so a scene inserted without
/// saying so is already hidden — which is exactly the mistake a count for a
/// player must not make, and the one this fixture first made.
async fn seed_scenes(
    db: &mut TestDb,
    conn: &mut PgConnection,
    world_id: Uuid,
    gm: Uuid,
) -> (Uuid, Uuid) {
    let open = insert_test_scene_named(db, world_id, gm, "Open Scene");
    let hidden = insert_test_scene_named(db, world_id, gm, "Hidden Scene");
    sqlx::query!("UPDATE scenes SET hidden = false WHERE scene_id = $1", open)
        .execute(&mut *conn)
        .await
        .expect("open a scene");
    sqlx::query!(
        "UPDATE scenes SET hidden = true WHERE scene_id = $1",
        hidden
    )
    .execute(&mut *conn)
    .await
    .expect("hide a scene");
    (open, hidden)
}

/// One token standing on a scene.
async fn insert_token(conn: &mut PgConnection, scene_id: Uuid) {
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, created_at, updated_at)
         VALUES ($1, $2, 0.0, 0.0, 0.0, 1.0, $3, $3)",
        Uuid::now_v7(),
        scene_id,
        now,
    )
    .execute(conn)
    .await
    .expect("place a token");
}

/// An NPC that is hidden from players, plus a character anyone may see.
async fn seed_actors(
    db: &mut TestDb,
    conn: &mut PgConnection,
    world_id: Uuid,
    scene_id: Uuid,
    gm: Uuid,
) {
    // Two hidden NPCs, from `insert_test_actor`'s defaults (is_npc = true,
    // visible_to_players defaulting false).
    insert_test_actor(db, world_id, scene_id, gm);
    insert_test_actor(db, world_id, scene_id, gm);
    // One player character.
    let character = insert_test_actor(db, world_id, scene_id, gm);
    sqlx::query!(
        "UPDATE world_actors SET is_npc = false, actor_type = 'character' WHERE id = $1",
        character,
    )
    .execute(conn)
    .await
    .expect("make one actor a character");
}

#[tokio::test]
async fn a_game_master_is_told_every_figure_including_npcs() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::test_support::own_connection()
        .await
        .expect("a connection");
    let gm = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);
    let (open, hidden) = seed_scenes(&mut db, &mut conn, world_id, gm).await;
    seed_actors(&mut db, &mut conn, world_id, open, gm).await;
    insert_token(&mut conn, open).await;
    insert_token(&mut conn, hidden).await;

    let schema = schema(state.clone());
    let stats = data(ask(&schema, as_user(gm), world_id).await);
    let stats = &stats["worldStatistics"];

    // Both scenes, the hidden one included: a Game Master's own scene is not
    // hidden from them.
    assert_eq!(stats["scenes"], 2);
    // The creator counts even with no `world_members` row of their own.
    assert_eq!(stats["members"], 1);
    assert_eq!(stats["membersWithCharacter"], 0);
    assert_eq!(stats["characters"], 1);
    assert_eq!(stats["npcs"], 2);
    assert_eq!(stats["tokens"], 2);
    assert!(stats["activeEncounter"].is_null());
}

#[tokio::test]
async fn a_player_is_told_fewer_figures_and_never_a_hidden_one() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::test_support::own_connection()
        .await
        .expect("a connection");
    let gm = insert_test_user(&mut db);
    let player = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world_id, player, "Player");
    let (open, hidden) = seed_scenes(&mut db, &mut conn, world_id, gm).await;
    seed_actors(&mut db, &mut conn, world_id, open, gm).await;
    insert_token(&mut conn, open).await;
    insert_token(&mut conn, hidden).await;

    let schema = schema(state.clone());
    let stats = data(ask(&schema, as_user(player), world_id).await);
    let stats = &stats["worldStatistics"];

    // The hidden scene is not in the total. A count that included it would
    // announce a place this player has not been shown.
    assert_eq!(stats["scenes"], 1);
    // Nor are the tokens standing on it, for the same reason.
    assert_eq!(stats["tokens"], 1);
    // The player's own row plus the creator, who has none.
    assert_eq!(stats["members"], 2);
    assert_eq!(stats["characters"], 1);
    // Absent, not zero and not "the ones you can see": the two hidden NPCs
    // must not be countable into a figure this player can read.
    assert!(
        stats["npcs"].is_null(),
        "a player was told an NPC figure: {:?}",
        stats["npcs"]
    );
}

#[tokio::test]
async fn a_claimed_character_counts_its_holder_and_a_running_fight_is_reported() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::test_support::own_connection()
        .await
        .expect("a connection");
    let gm = insert_test_user(&mut db);
    let player = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world_id, player, "Player");
    let scene = insert_test_scene_named(&mut db, world_id, gm, "Open Scene");
    let character = insert_test_actor(&mut db, world_id, scene, gm);
    sqlx::query!(
        "UPDATE world_actors SET is_npc = false WHERE id = $1",
        character
    )
    .execute(&mut *conn)
    .await
    .expect("make the actor a character");

    let member_id = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
        world_id,
        player,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("the player's membership row");
    sqlx::query!(
        "INSERT INTO world_actor_claims (id, actor_id, world_member_id) VALUES ($1, $2, $3)",
        Uuid::now_v7(),
        character,
        member_id,
    )
    .execute(&mut *conn)
    .await
    .expect("claim the character");

    let combat_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_combats (id, world_id, scene_id, round, created_by, created_at, updated_at)
         VALUES ($1, $2, $3, 3, $4, $5, $5)",
        combat_id,
        world_id,
        Some(scene),
        gm,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("start a fight");
    for (index, label) in ["Hero", "Goblin"].iter().enumerate() {
        sqlx::query!(
            "INSERT INTO world_combatants
                 (id, combat_id, label, initiative, tiebreak, is_npc, active, kind,
                  created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'creature', $8, $8)",
            Uuid::now_v7(),
            combat_id,
            *label,
            20 - index as i32,
            index as i32,
            index == 1,
            index == 0,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("add a combatant");
    }

    let schema = schema(state.clone());
    let stats = data(ask(&schema, as_user(player), world_id).await);
    let stats = &stats["worldStatistics"];

    assert_eq!(stats["members"], 2);
    assert_eq!(stats["membersWithCharacter"], 1);
    assert_eq!(stats["activeEncounter"]["round"], 3);
    assert_eq!(stats["activeEncounter"]["combatants"], 2);
}

#[tokio::test]
async fn a_stranger_is_refused() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let stranger = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);

    let schema = schema(state.clone());
    let response = ask(&schema, as_user(stranger), world_id).await;
    assert!(
        !response.errors.is_empty(),
        "a non-member was told this world's figures"
    );
}

/// The owner's five-year campaign: forty scenes and two thousand tokens.
///
/// The claim is that the dashboard costs the same at this size as at three
/// scenes, because the answer is a handful of counts rather than rows. The
/// bound is generous on purpose, because a shared test machine is noisy. A
/// regression to loading every token would still land far outside it. The
/// elapsed time is printed so a run can report it.
#[tokio::test]
// The timings are read by a person with --nocapture; the assertions are the test.
#[allow(clippy::print_stdout)]
async fn forty_scenes_and_two_thousand_tokens_are_counted_without_loading_them() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::test_support::own_connection()
        .await
        .expect("a connection");
    let gm = insert_test_user(&mut db);
    let small_world = insert_test_world(&mut db, gm);
    let big_world = insert_test_world(&mut db, gm);
    for index in 0..3 {
        insert_test_scene_named(&mut db, small_world, gm, &format!("Small {index}"));
    }

    let now = chrono::Utc::now().naive_utc();
    let mut scene_ids = Vec::with_capacity(40);
    for index in 0..40 {
        let id = insert_test_scene_named(&mut db, big_world, gm, &format!("Session {index}"));
        scene_ids.push(id);
    }
    sqlx::query!(
        "UPDATE scenes SET hidden = false WHERE world_id = $1",
        big_world
    )
    .execute(&mut *conn)
    .await
    .expect("open the scenes");
    let token_ids: Vec<Uuid> = (0..2_000).map(|_| Uuid::now_v7()).collect();
    let token_scenes: Vec<Uuid> = (0..2_000)
        .map(|index| scene_ids[index % scene_ids.len()])
        .collect();
    for (ids, scenes) in token_ids.chunks(500).zip(token_scenes.chunks(500)) {
        sqlx::query!(
            "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, created_at, updated_at)
             SELECT id, scene, 0.0, 0.0, 0.0, 1.0, $3, $3
             FROM UNNEST($1::uuid[], $2::uuid[]) AS t(id, scene)",
            ids,
            scenes,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("place two thousand tokens");
    }

    let schema = schema(state.clone());
    // Warm the schema and the pool, so the first measurement is not paying
    // for either.
    let _ = ask(&schema, as_user(gm), small_world).await;

    let started = std::time::Instant::now();
    let small = data(ask(&schema, as_user(gm), small_world).await);
    let small_elapsed = started.elapsed();

    let started = std::time::Instant::now();
    let big = data(ask(&schema, as_user(gm), big_world).await);
    let big_elapsed = started.elapsed();

    println!(
        "[world-statistics] 3 scenes / 0 tokens: {small_elapsed:?}; 40 scenes / 2000 tokens: {big_elapsed:?}"
    );

    assert_eq!(small["worldStatistics"]["scenes"], 3);
    assert_eq!(big["worldStatistics"]["scenes"], 40);
    assert_eq!(big["worldStatistics"]["tokens"], 2_000);
    assert!(
        big_elapsed < std::time::Duration::from_millis(500),
        "counting a large world took {big_elapsed:?}"
    );
}
