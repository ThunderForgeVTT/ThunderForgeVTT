//! Spec 107 T057: consent, connections and world capabilities.

use async_graphql::Request;
use chrono::Utc;
use uuid::Uuid;

use super::*;
use crate::auth_middleware::AuthenticatedUser;
use crate::mcp::oauth::store::{AuthorizeRequest, Registration, begin, find_client, register};
use crate::schema::assistant_connection_worlds;
use crate::test_support::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_app_state, try_test_connection,
};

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

fn claim(conn: &mut PgConnection, world: Uuid, user: Uuid, actor: Uuid) {
    let member: Uuid = world_members::table
        .filter(world_members::world_id.eq(world))
        .filter(world_members::user_id.eq(user))
        .select(world_members::id)
        .first(conn)
        .unwrap();
    diesel::insert_into(world_actor_claims::table)
        .values((
            world_actor_claims::id.eq(Uuid::now_v7()),
            world_actor_claims::actor_id.eq(actor),
            world_actor_claims::world_member_id.eq(member),
        ))
        .execute(conn)
        .unwrap();
}

fn table(conn: &mut PgConnection) -> Table {
    let gm = insert_test_user(conn);
    let player = insert_test_user(conn);
    let world = insert_test_world(conn, gm);
    insert_test_world_member(conn, world, gm, "Owner");
    insert_test_world_member(conn, world, player, "Player");
    let scene = insert_test_scene(conn, world, gm);
    let gms_character = insert_test_actor(conn, world, scene, gm);
    let players_character = insert_test_actor(conn, world, scene, gm);
    let unclaimed = insert_test_actor(conn, world, scene, gm);
    // Both are player characters. The Game Master's is theirs to play
    // (they never claim one); the player's was made by the Game Master and
    // claimed, so it is the player's alone.
    diesel::update(
        world_actors::table.filter(world_actors::id.eq_any([gms_character, players_character])),
    )
    .set(world_actors::is_npc.eq(false))
    .execute(conn)
    .unwrap();
    claim(conn, world, player, players_character);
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

fn consent_request(conn: &mut PgConnection, scope: &str) -> Uuid {
    let client = register(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .unwrap();
    let client = find_client(conn, &client.client_id).unwrap().unwrap();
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
    begin(conn, &client, &ask, RESOURCE, Utc::now()).unwrap()
}

fn offered(conn: &mut PgConnection, user: Uuid, world: Uuid) -> Option<WorldChoice> {
    offered_worlds(conn, user)
        .unwrap()
        .into_iter()
        .find(|c| c.world_id == world)
}

#[test]
fn a_new_world_reads_the_defaults_and_offers_only_its_game_masters() {
    let mut conn = try_test_connection().expect("db");
    let t = table(&mut conn);
    assert_eq!(
        world_capabilities(&mut conn, t.world).unwrap(),
        caps(false, false, true, false)
    );

    let gm = offered(&mut conn, t.gm, t.world).expect("offered to its Game Master");
    assert!(gm.game_master_offered);
    assert_eq!(
        gm.characters.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![t.gms_character],
        "their own player character; not an NPC, not a player's claimed character"
    );
    assert!(
        offered(&mut conn, t.player, t.world).is_none(),
        "players connect off by default"
    );

    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(true, false, true, false),
        Utc::now(),
    )
    .unwrap();
    let player = offered(&mut conn, t.player, t.world).expect("now offered");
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
    .unwrap();
    assert!(
        offered(&mut conn, t.gm, t.world).is_none(),
        "Game Masters connect off"
    );
}

#[test]
fn perspectives_are_checked_against_what_is_offered() {
    let mut conn = try_test_connection().expect("db");
    let t = table(&mut conn);
    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(true, false, true, false),
        Utc::now(),
    )
    .unwrap();
    let ask = |perspective, actor_id| {
        [WorldAsk {
            world_id: t.world,
            perspective,
            actor_id,
        }]
    };

    assert!(check_choices(&mut conn, t.gm, &ask(Perspective::GameMaster, None)).is_ok());
    assert!(
        check_choices(
            &mut conn,
            t.gm,
            &ask(Perspective::Character, Some(t.gms_character))
        )
        .is_ok()
    );
    assert!(
        check_choices(
            &mut conn,
            t.gm,
            &ask(Perspective::Character, Some(t.unclaimed))
        )
        .is_err(),
        "not claimed"
    );
    assert!(
        check_choices(&mut conn, t.player, &ask(Perspective::GameMaster, None)).is_err(),
        "a player is no GM"
    );
    assert!(
        check_choices(
            &mut conn,
            t.player,
            &ask(Perspective::Character, Some(t.players_character))
        )
        .is_ok()
    );
    assert!(
        check_choices(
            &mut conn,
            t.player,
            &ask(Perspective::Character, Some(t.gms_character))
        )
        .is_err()
    );
    assert!(check_choices(&mut conn, t.player, &ask(Perspective::Character, None)).is_err());
    assert!(
        check_choices(&mut conn, t.player, &[]).is_err(),
        "at least one world"
    );
    let twice = [
        ask(Perspective::GameMaster, None)[0],
        ask(Perspective::GameMaster, None)[0],
    ];
    assert!(check_choices(&mut conn, t.gm, &twice).is_err());

    let stranger = insert_test_user(&mut conn);
    assert!(check_choices(&mut conn, stranger, &ask(Perspective::GameMaster, None)).is_err());
}

#[test]
fn the_person_keeps_some_of_the_scopes_asked_never_more() {
    let mut conn = try_test_connection().expect("db");
    let t = table(&mut conn);
    let id = consent_request(&mut conn, "world:read lore:write");
    let request = store::open_request(&mut conn, id, t.gm, Utc::now())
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

#[test]
fn turning_a_connect_capability_off_takes_those_worlds_and_a_write_capability_does_not() {
    let mut conn = try_test_connection().expect("db");
    let t = table(&mut conn);
    let now = Utc::now();
    set_capabilities(&mut conn, t.world, t.gm, caps(true, true, true, true), now).unwrap();
    let connect = |conn: &mut PgConnection, user, perspective, actor_id| {
        let id = consent_request(conn, "world:read lore:write");
        let request = store::open_request(conn, id, user, now).unwrap().unwrap();
        store::approve(
            conn,
            &request,
            user,
            &[ApprovedWorld {
                world_id: t.world,
                perspective,
                actor_id,
            }],
            &request.scopes(),
            now,
        )
        .unwrap();
    };
    connect(&mut conn, t.gm, Perspective::GameMaster, None);
    connect(
        &mut conn,
        t.gm,
        Perspective::Character,
        Some(t.gms_character),
    );
    connect(
        &mut conn,
        t.player,
        Perspective::Character,
        Some(t.players_character),
    );
    let rows = |conn: &mut PgConnection| -> Vec<(String, Option<Uuid>)> {
        let mut rows: Vec<(String, Option<Uuid>)> = assistant_connection_worlds::table
            .filter(assistant_connection_worlds::world_id.eq(t.world))
            .select((
                assistant_connection_worlds::perspective,
                assistant_connection_worlds::actor_id,
            ))
            .load(conn)
            .unwrap();
        rows.sort();
        rows
    };
    assert_eq!(rows(&mut conn).len(), 3);

    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(true, false, true, false),
        now,
    )
    .unwrap();
    assert_eq!(
        rows(&mut conn).len(),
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
    .unwrap();
    let left = rows(&mut conn);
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
    .unwrap();
    assert!(
        rows(&mut conn).is_empty(),
        "the Game Master's, character included"
    );
}

#[test]
fn players_write_is_stored_but_read_off_while_players_cannot_connect() {
    let mut conn = try_test_connection().expect("db");
    let t = table(&mut conn);
    set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        caps(false, true, true, false),
        Utc::now(),
    )
    .unwrap();
    assert!(
        !world_capabilities(&mut conn, t.world)
            .unwrap()
            .players_write
    );
    let shown = capabilities_for(&mut conn, t.world, true).unwrap();
    assert!(!shown.players_write);
    assert_eq!(shown.updated_by.map(|u| u.id), Some(t.gm), "who changed it");
    assert!(shown.updated_at.is_some());
    assert!(
        capabilities_for(&mut conn, t.world, false)
            .unwrap()
            .updated_by
            .is_none(),
        "not to players"
    );
}

#[test]
fn connections_are_listed_and_revoked_only_by_their_person() {
    let mut conn = try_test_connection().expect("db");
    let t = table(&mut conn);
    let now = Utc::now();
    let id = consent_request(&mut conn, "world:read");
    let request = store::open_request(&mut conn, id, t.gm, now)
        .unwrap()
        .unwrap();
    store::approve(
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
    .unwrap();
    let mine = my_connections(&mut conn, t.gm).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].client_name, "Claude");
    assert_eq!(
        mine[0].worlds[0].perspective,
        AssistantPerspective::GameMaster
    );
    assert_eq!(mine[0].scopes[0].id, "world:read");
    assert!(!mine[0].scopes[0].explanation.is_empty());
    assert!(my_connections(&mut conn, t.player).unwrap().is_empty());

    assert!(
        !revoke_own(&mut conn, t.player, mine[0].id, now).unwrap(),
        "not theirs"
    );
    assert!(revoke_own(&mut conn, t.gm, mine[0].id, now).unwrap());
    assert!(my_connections(&mut conn, t.gm).unwrap().is_empty());
    assert!(
        !revoke_own(&mut conn, t.gm, mine[0].id, now).unwrap(),
        "already ended"
    );
}

#[test]
fn calls_page_newest_first() {
    let mut conn = try_test_connection().expect("db");
    let t = table(&mut conn);
    let now = Utc::now();
    let id = consent_request(&mut conn, "world:read");
    let request = store::open_request(&mut conn, id, t.gm, now)
        .unwrap()
        .unwrap();
    store::approve(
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
    .unwrap();
    let connection = my_connections(&mut conn, t.gm).unwrap()[0].id;
    for (i, tool) in ["a", "b", "c"].iter().enumerate() {
        diesel::insert_into(assistant_calls::table)
            .values((
                assistant_calls::connection_id.eq(connection),
                assistant_calls::tool.eq(*tool),
                assistant_calls::outcome.eq("ok"),
                assistant_calls::duration_ms.eq(1),
                assistant_calls::bytes_in.eq(0),
                assistant_calls::bytes_out.eq(0),
                assistant_calls::at.eq(now + chrono::Duration::seconds(i as i64)),
            ))
            .execute(&mut conn)
            .unwrap();
    }
    let first = call_page(&mut conn, connection, 2, None).unwrap();
    assert_eq!(
        first
            .calls
            .iter()
            .map(|c| c.tool.as_str())
            .collect::<Vec<_>>(),
        vec!["c", "b"]
    );
    let rest = call_page(&mut conn, connection, 2, first.next_cursor.as_deref()).unwrap();
    assert_eq!(
        rest.calls
            .iter()
            .map(|c| c.tool.as_str())
            .collect::<Vec<_>>(),
        vec!["a"]
    );
    assert!(rest.next_cursor.is_none());
    assert_eq!(usage(&mut conn, connection, now).unwrap().content_writes, 0);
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
        let mut conn = state.db_pool.get().unwrap();
        let t = table(&mut conn);
        let request = consent_request(&mut conn, "world:read");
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
