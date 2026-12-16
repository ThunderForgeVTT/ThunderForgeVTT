//! Spec 107 T057: consent, connections and world capabilities.

use async_graphql::Request;
use chrono::Utc;
use uuid::Uuid;

use super::*;
use crate::auth_middleware::AuthenticatedUser;
use crate::mcp::oauth::store::{AuthorizeRequest, Registration};
use crate::mcp::oauth::store_pg::{
    approve_pg, begin_pg, find_client_pg, open_request_pg, register_pg,
};
use crate::test_support::pg::{
    TestDb, insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;
use sqlx::PgConnection;

const RESOURCE: &str = "https://vtt.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";

struct Table {
    world: Uuid,
    gm: Uuid,
    player: Uuid,
    gms_character: Uuid,
    players_character: Uuid,
    unclaimed: Uuid,
}

async fn claim(conn: &mut PgConnection, world: Uuid, user: Uuid, actor: Uuid) {
    let member = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
        world,
        user,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_actor_claims (id, actor_id, world_member_id) VALUES ($1, $2, $3)",
        Uuid::now_v7(),
        actor,
        member,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

async fn table(db: &mut TestDb, conn: &mut PgConnection) -> Table {
    let gm = insert_test_user(db);
    let player = insert_test_user(db);
    let world = insert_test_world(db, gm);
    insert_test_world_member(db, world, gm, "Owner");
    insert_test_world_member(db, world, player, "Player");
    let scene = insert_test_scene(db, world, gm);
    let gms_character = insert_test_actor(db, world, scene, gm);
    let players_character = insert_test_actor(db, world, scene, gm);
    let unclaimed = insert_test_actor(db, world, scene, gm);
    // Both are player characters. The Game Master's is theirs to play
    // (they never claim one); the player's was made by the Game Master and
    // claimed, so it is the player's alone.
    sqlx::query!(
        "UPDATE world_actors SET is_npc = false WHERE id = ANY($1)",
        &[gms_character, players_character] as &[Uuid],
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    claim(conn, world, player, players_character).await;
    Table {
        world,
        gm,
        player,
        gms_character,
        players_character,
        unclaimed,
    }
}

fn caps(
    players_connect: bool,
    players_write: bool,
    game_masters_connect: bool,
    gm_character_write: bool,
) -> WorldCapabilities {
    WorldCapabilities {
        players_connect,
        players_write,
        game_masters_connect,
        gm_character_write,
    }
}

async fn consent_request(conn: &mut PgConnection, scope: &str) -> Uuid {
    let client = register_pg(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .await
    .unwrap();
    let client = find_client_pg(conn, &client.client_id)
        .await
        .unwrap()
        .unwrap();
    let ask = AuthorizeRequest {
        response_type: Some("code".into()),
        client_id: Some(client.client_id.clone()),
        redirect_uri: Some(REDIRECT.into()),
        state: Some("s".into()),
        code_challenge: Some("x".repeat(43)),
        code_challenge_method: Some("S256".into()),
        scope: Some(scope.into()),
        resource: Some(RESOURCE.into()),
    };
    begin_pg(conn, &client, &ask, RESOURCE, Utc::now())
        .await
        .unwrap()
}

async fn offered(conn: &mut PgConnection, user: Uuid, world: Uuid) -> Option<WorldChoice> {
    offered_worlds(conn, user)
        .await
        .unwrap()
        .into_iter()
        .find(|c| c.world_id == world)
}

#[tokio::test]
async fn a_new_world_reads_the_defaults_and_offers_only_its_game_masters() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut db, &mut conn).await;
    assert_eq!(
        world_capabilities_pg(&mut conn, t.world).await.unwrap(),
        caps(false, false, true, false)
    );

    let gm = offered(&mut conn, t.gm, t.world)
        .await
        .expect("offered to its Game Master");
    assert!(gm.game_master_offered);
    assert_eq!(
        gm.characters.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![t.gms_character],
        "their own player character; not an NPC, not a player's claimed character"
    );
    assert!(
        offered(&mut conn, t.player, t.world).await.is_none(),
        "players connect off by default"
    );

    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(true, false, true, false),
        Utc::now(),
    )
    .await
    .unwrap();
    let player = offered(&mut conn, t.player, t.world)
        .await
        .expect("now offered");
    assert!(!player.game_master_offered);
    assert_eq!(
        player
            .characters
            .iter()
            .map(|(id, _)| *id)
            .collect::<Vec<_>>(),
        vec![t.players_character]
    );

    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(true, false, false, false),
        Utc::now(),
    )
    .await
    .unwrap();
    assert!(
        offered(&mut conn, t.gm, t.world).await.is_none(),
        "Game Masters connect off"
    );
}

#[tokio::test]
async fn perspectives_are_checked_against_what_is_offered() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut db, &mut conn).await;
    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(true, false, true, false),
        Utc::now(),
    )
    .await
    .unwrap();
    let ask = |perspective, actor_id| {
        [WorldAsk {
            world_id: t.world,
            perspective,
            actor_id,
        }]
    };

    assert!(
        check_choices(&mut conn, t.gm, &ask(Perspective::GameMaster, None))
            .await
            .is_ok()
    );
    assert!(
        check_choices(
            &mut conn,
            t.gm,
            &ask(Perspective::Character, Some(t.gms_character))
        )
        .await
        .is_ok()
    );
    assert!(
        check_choices(
            &mut conn,
            t.gm,
            &ask(Perspective::Character, Some(t.unclaimed))
        )
        .await
        .is_err(),
        "not claimed"
    );
    assert!(
        check_choices(&mut conn, t.player, &ask(Perspective::GameMaster, None))
            .await
            .is_err(),
        "a player is no GM"
    );
    assert!(
        check_choices(
            &mut conn,
            t.player,
            &ask(Perspective::Character, Some(t.players_character))
        )
        .await
        .is_ok()
    );
    assert!(
        check_choices(
            &mut conn,
            t.player,
            &ask(Perspective::Character, Some(t.gms_character))
        )
        .await
        .is_err()
    );
    assert!(
        check_choices(&mut conn, t.player, &ask(Perspective::Character, None))
            .await
            .is_err()
    );
    assert!(
        check_choices(&mut conn, t.player, &[]).await.is_err(),
        "at least one world"
    );
    let twice = [
        ask(Perspective::GameMaster, None)[0],
        ask(Perspective::GameMaster, None)[0],
    ];
    assert!(check_choices(&mut conn, t.gm, &twice).await.is_err());

    let stranger = insert_test_user(&mut db);
    assert!(
        check_choices(&mut conn, stranger, &ask(Perspective::GameMaster, None))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn the_person_keeps_some_of_the_scopes_asked_never_more() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut db, &mut conn).await;
    let id = consent_request(&mut conn, "world:read lore:write").await;
    let request = open_request_pg(&mut conn, id, t.gm, Utc::now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        check_scopes(&request, &["world:read".into()]).unwrap(),
        vec!["world:read".to_owned()]
    );
    assert!(
        check_scopes(&request, &["items:write".into()]).is_err(),
        "not asked for"
    );
    assert!(check_scopes(&request, &[]).is_err());
}

#[tokio::test]
async fn turning_a_connect_capability_off_takes_those_worlds_and_a_write_capability_does_not() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut db, &mut conn).await;
    let now = Utc::now();
    set_capabilities(&mut conn, t.world, t.gm, caps(true, true, true, true), now)
        .await
        .unwrap();
    async fn connect(
        conn: &mut PgConnection,
        world: Uuid,
        user: Uuid,
        perspective: Perspective,
        actor_id: Option<Uuid>,
        now: DateTime<Utc>,
    ) {
        let id = consent_request(conn, "world:read lore:write").await;
        let request = open_request_pg(conn, id, user, now).await.unwrap().unwrap();
        approve_pg(
            conn,
            &request,
            user,
            &[ApprovedWorld {
                world_id: world,
                perspective,
                actor_id,
            }],
            &request.scopes(),
            now,
        )
        .await
        .unwrap();
    }
    connect(&mut conn, t.world, t.gm, Perspective::GameMaster, None, now).await;
    connect(
        &mut conn,
        t.world,
        t.gm,
        Perspective::Character,
        Some(t.gms_character),
        now,
    )
    .await;
    connect(
        &mut conn,
        t.world,
        t.player,
        Perspective::Character,
        Some(t.players_character),
        now,
    )
    .await;
    async fn rows_in(conn: &mut PgConnection, world: Uuid) -> Vec<(String, Option<Uuid>)> {
        let mut rows: Vec<(String, Option<Uuid>)> = sqlx::query!(
            "SELECT perspective, actor_id FROM assistant_connection_worlds WHERE world_id = $1",
            world,
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap()
        .into_iter()
        .map(|r| (r.perspective, r.actor_id))
        .collect();
        rows.sort();
        rows
    }
    assert_eq!(rows_in(&mut conn, t.world).await.len(), 3);

    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(true, false, true, false),
        now,
    )
    .await
    .unwrap();
    assert_eq!(
        rows_in(&mut conn, t.world).await.len(),
        3,
        "writing off keeps the connections"
    );

    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(false, false, true, false),
        now,
    )
    .await
    .unwrap();
    let left = rows_in(&mut conn, t.world).await;
    assert_eq!(
        left,
        {
            let mut v = vec![
                ("game_master".to_owned(), None),
                ("character".to_owned(), Some(t.gms_character)),
            ];
            v.sort();
            v
        },
        "only the player's went"
    );

    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(false, false, false, false),
        now,
    )
    .await
    .unwrap();
    assert!(
        rows_in(&mut conn, t.world).await.is_empty(),
        "the Game Master's, character included"
    );
}

#[tokio::test]
async fn players_write_is_stored_but_read_off_while_players_cannot_connect() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut db, &mut conn).await;
    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(false, true, true, false),
        Utc::now(),
    )
    .await
    .unwrap();
    assert!(
        !world_capabilities_pg(&mut conn, t.world)
            .await
            .unwrap()
            .players_write
    );
    let shown = capabilities_for_pg(&mut conn, t.world, true).await.unwrap();
    assert!(!shown.players_write);
    assert_eq!(shown.updated_by.map(|u| u.id), Some(t.gm), "who changed it");
    assert!(shown.updated_at.is_some());
    assert!(
        capabilities_for_pg(&mut conn, t.world, false)
            .await
            .unwrap()
            .updated_by
            .is_none(),
        "not to players"
    );
}

#[tokio::test]
async fn connections_are_listed_and_revoked_only_by_their_person() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut db, &mut conn).await;
    let now = Utc::now();
    let id = consent_request(&mut conn, "world:read").await;
    let request = open_request_pg(&mut conn, id, t.gm, now)
        .await
        .unwrap()
        .unwrap();
    approve_pg(
        &mut conn,
        &request,
        t.gm,
        &[ApprovedWorld {
            world_id: t.world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
        &request.scopes(),
        now,
    )
    .await
    .unwrap();
    let mine = my_connections(&mut conn, t.gm).await.unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].client_name, "Claude");
    assert_eq!(
        mine[0].worlds[0].perspective,
        AssistantPerspective::GameMaster
    );
    assert_eq!(mine[0].scopes[0].id, "world:read");
    assert!(!mine[0].scopes[0].explanation.is_empty());
    assert!(
        my_connections(&mut conn, t.player)
            .await
            .unwrap()
            .is_empty()
    );

    assert!(
        !revoke_own(&mut conn, t.player, mine[0].id, now)
            .await
            .unwrap(),
        "not theirs"
    );
    assert!(revoke_own(&mut conn, t.gm, mine[0].id, now).await.unwrap());
    assert!(my_connections(&mut conn, t.gm).await.unwrap().is_empty());
    assert!(
        !revoke_own(&mut conn, t.gm, mine[0].id, now).await.unwrap(),
        "already ended"
    );
}

#[tokio::test]
async fn calls_page_newest_first() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut db, &mut conn).await;
    let now = Utc::now();
    let id = consent_request(&mut conn, "world:read").await;
    let request = open_request_pg(&mut conn, id, t.gm, now)
        .await
        .unwrap()
        .unwrap();
    approve_pg(
        &mut conn,
        &request,
        t.gm,
        &[ApprovedWorld {
            world_id: t.world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
        &request.scopes(),
        now,
    )
    .await
    .unwrap();
    let connection = my_connections(&mut conn, t.gm).await.unwrap()[0].id;
    for (i, tool) in ["a", "b", "c"].iter().enumerate() {
        sqlx::query!(
            "INSERT INTO assistant_calls
               (connection_id, tool, outcome, duration_ms, bytes_in, bytes_out, at)
             VALUES ($1, $2, 'ok', 1, 0, 0, $3)",
            connection,
            *tool,
            now + chrono::Duration::seconds(i as i64),
        )
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    let first = call_page(&mut conn, connection, 2, None).await.unwrap();
    assert_eq!(
        first
            .calls
            .iter()
            .map(|c| c.tool.as_str())
            .collect::<Vec<_>>(),
        vec!["c", "b"]
    );
    let rest = call_page(&mut conn, connection, 2, first.next_cursor.as_deref())
        .await
        .unwrap();
    assert_eq!(
        rest.calls
            .iter()
            .map(|c| c.tool.as_str())
            .collect::<Vec<_>>(),
        vec!["a"]
    );
    assert!(rest.next_cursor.is_none());
    assert_eq!(
        usage(&mut conn, connection, now)
            .await
            .unwrap()
            .content_writes,
        0
    );
}

fn signed_in(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "User".to_string(),
        disabled: false,
    }
}

#[tokio::test]
async fn a_player_cannot_set_capabilities_and_a_stranger_cannot_open_a_request() {
    let state = test_app_state();
    let (t, request) = {
        let mut db = test_db();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let t = table(&mut db, &mut conn).await;
        let request = consent_request(&mut conn, "world:read").await;
        (t, request)
    };
    let schema = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state)
    .finish();
    let set = format!(
        r#"mutation {{ setWorldAssistantCapabilities(worldId: "{}", input: {{ playersConnect: true, playersWrite: true, gameMastersConnect: true, gmCharacterWrite: true }}) {{ playersConnect }} }}"#,
        t.world
    );
    let refused = schema
        .execute(Request::new(set.clone()).data(signed_in(t.player)))
        .await;
    assert!(!refused.errors.is_empty(), "a player is refused");
    let done = schema
        .execute(Request::new(set).data(signed_in(t.gm)))
        .await;
    assert!(done.errors.is_empty(), "{:?}", done.errors);

    let open = format!(
        r#"{{ assistantConsentRequest(id: "{request}") {{ clientName worlds {{ name }} }} }}"#
    );
    let gm = schema
        .execute(Request::new(open.clone()).data(signed_in(t.gm)))
        .await;
    assert!(gm.errors.is_empty(), "{:?}", gm.errors);
    assert_eq!(
        gm.data.into_json().unwrap()["assistantConsentRequest"]["clientName"],
        "Claude"
    );
    let other = schema
        .execute(Request::new(open).data(signed_in(t.player)))
        .await;
    assert_eq!(
        other.data.into_json().unwrap()["assistantConsentRequest"],
        serde_json::Value::Null,
        "claimed by the GM"
    );

    let world = format!(
        r#"{{ world(id: "{}") {{ assistantCapabilities {{ playersWrite updatedBy {{ id }} }} }} }}"#,
        t.world
    );
    let seen = schema
        .execute(Request::new(world).data(signed_in(t.player)))
        .await;
    let seen = seen.data.into_json().unwrap();
    assert_eq!(seen["world"]["assistantCapabilities"]["playersWrite"], true);
    assert_eq!(
        seen["world"]["assistantCapabilities"]["updatedBy"],
        serde_json::Value::Null
    );
}
