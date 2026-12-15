//! Spec 107 T059: connections end when what they stood on ends.

use chrono::{Duration, Utc};
use uuid::Uuid;

use super::*;
use crate::mcp::grant::Perspective;
use crate::mcp::oauth::store::{self, ApprovedWorld, AuthorizeRequest, Registration};
use crate::schema::{users, world_actor_claims, world_members};
use crate::test_support::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_app_state,
};

const RESOURCE: &str = "https://vtt.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";

/// A live connection of `user` to `world` as `perspective`.
fn connect(
    conn: &mut PgConnection,
    user: Uuid,
    world: Uuid,
    perspective: Perspective,
    actor_id: Option<Uuid>,
) -> Uuid {
    let now = Utc::now();
    let client = store::register(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .unwrap();
    let client = store::find_client(conn, &client.client_id)
        .unwrap()
        .unwrap();
    let ask = AuthorizeRequest {
        response_type: Some("code".into()),
        client_id: Some(client.client_id.clone()),
        redirect_uri: Some(REDIRECT.into()),
        code_challenge: Some("x".repeat(43)),
        code_challenge_method: Some("S256".into()),
        scope: Some("world:read".into()),
        resource: Some(RESOURCE.into()),
        ..AuthorizeRequest::default()
    };
    let id = store::begin(conn, &client, &ask, RESOURCE, now).unwrap();
    let request = store::open_request(conn, id, user, now).unwrap().unwrap();
    store::approve(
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
    .unwrap();
    assistant_connections::table
        .filter(assistant_connections::user_id.eq(user))
        .order(assistant_connections::created_at.desc())
        .select(assistant_connections::id)
        .first(conn)
        .unwrap()
}

fn reason(conn: &mut PgConnection, connection: Uuid) -> Option<String> {
    assistant_connections::table
        .find(connection)
        .select(assistant_connections::revoked_reason)
        .first(conn)
        .unwrap()
}

fn reaches(conn: &mut PgConnection, connection: Uuid) -> i64 {
    assistant_connection_worlds::table
        .filter(assistant_connection_worlds::connection_id.eq(connection))
        .count()
        .get_result(conn)
        .unwrap()
}

#[tokio::test]
async fn signing_out_everywhere_ends_every_connection() {
    let state = test_app_state();
    let (user, a, b) = {
        let mut conn = state.db_pool.get().unwrap();
        let user = insert_test_user(&mut conn);
        let world = insert_test_world(&mut conn, user);
        insert_test_world_member(&mut conn, world, user, "Owner");
        let a = connect(&mut conn, user, world, Perspective::GameMaster, None);
        let b = connect(&mut conn, user, world, Perspective::GameMaster, None);
        (user, a, b)
    };
    crate::auth::session_registry::end_all_sessions(&state, user)
        .await
        .unwrap();
    let mut conn = state.db_pool.get().unwrap();
    assert_eq!(
        reason(&mut conn, a).as_deref(),
        Some("signed_out_everywhere")
    );
    assert_eq!(
        reason(&mut conn, b).as_deref(),
        Some("signed_out_everywhere")
    );
}

#[test]
fn revoking_all_keeps_the_first_reason_and_spares_others() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().unwrap();
    let (user, other) = (insert_test_user(&mut conn), insert_test_user(&mut conn));
    let world = insert_test_world(&mut conn, user);
    insert_test_world_member(&mut conn, world, user, "Owner");
    insert_test_world_member(&mut conn, world, other, "GM");
    let mine = connect(&mut conn, user, world, Perspective::GameMaster, None);
    let theirs = connect(&mut conn, other, world, Perspective::GameMaster, None);
    assert_eq!(
        revoke_all(&mut conn, user, "password_changed", Utc::now()).unwrap(),
        1
    );
    assert_eq!(
        revoke_all(&mut conn, user, "suspended", Utc::now()).unwrap(),
        0,
        "already ended"
    );
    assert_eq!(reason(&mut conn, mine).as_deref(), Some("password_changed"));
    assert_eq!(reason(&mut conn, theirs), None);
}

#[test]
fn deleting_the_account_deletes_its_connections() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().unwrap();
    let owner = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, owner);
    let player = insert_test_user(&mut conn);
    insert_test_world_member(&mut conn, world, player, "GM");
    let connection = connect(&mut conn, player, world, Perspective::GameMaster, None);
    diesel::delete(world_members::table.filter(world_members::user_id.eq(player)))
        .execute(&mut conn)
        .unwrap();
    diesel::delete(users::table.find(player))
        .execute(&mut conn)
        .unwrap();
    let left: i64 = assistant_connections::table
        .find(connection)
        .count()
        .get_result(&mut conn)
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn removing_a_member_takes_their_connections_out_of_that_world() {
    let state = test_app_state();
    let (owner, gm, world, connection) = {
        let mut conn = state.db_pool.get().unwrap();
        let owner = insert_test_user(&mut conn);
        let gm = insert_test_user(&mut conn);
        let world = insert_test_world(&mut conn, owner);
        insert_test_world_member(&mut conn, world, owner, "Owner");
        insert_test_world_member(&mut conn, world, gm, "GM");
        let connection = connect(&mut conn, gm, world, Perspective::GameMaster, None);
        (owner, gm, world, connection)
    };
    crate::graphql::mutations_invites::remove_member_impl(&state, owner, world, gm)
        .await
        .unwrap();
    let mut conn = state.db_pool.get().unwrap();
    assert_eq!(reaches(&mut conn, connection), 0);
    assert_eq!(
        reason(&mut conn, connection),
        None,
        "the connection itself stays, reaching nothing here"
    );
}

#[tokio::test]
async fn unclaiming_a_character_takes_connections_as_it() {
    let state = test_app_state();
    let (gm, actor, connection) = {
        let mut conn = state.db_pool.get().unwrap();
        let gm = insert_test_user(&mut conn);
        let player = insert_test_user(&mut conn);
        let world = insert_test_world(&mut conn, gm);
        insert_test_world_member(&mut conn, world, gm, "Owner");
        insert_test_world_member(&mut conn, world, player, "Player");
        let scene = insert_test_scene(&mut conn, world, gm);
        let actor = insert_test_actor(&mut conn, world, scene, gm);
        let member: Uuid = world_members::table
            .filter(world_members::world_id.eq(world))
            .filter(world_members::user_id.eq(player))
            .select(world_members::id)
            .first(&mut conn)
            .unwrap();
        diesel::insert_into(world_actor_claims::table)
            .values((
                world_actor_claims::id.eq(Uuid::now_v7()),
                world_actor_claims::actor_id.eq(actor),
                world_actor_claims::world_member_id.eq(member),
            ))
            .execute(&mut conn)
            .unwrap();
        crate::graphql::assistants::set_capabilities(
            &mut conn,
            world,
            gm,
            crate::mcp::grant::WorldCapabilities {
                players_connect: true,
                players_write: false,
                game_masters_connect: true,
                gm_character_write: false,
            },
            Utc::now(),
        )
        .unwrap();
        let connection = connect(
            &mut conn,
            player,
            world,
            Perspective::Character,
            Some(actor),
        );
        (gm, actor, connection)
    };
    crate::graphql::mutations_actor_claims::unclaim_actor_impl(&state, gm, false, actor, None)
        .await
        .expect("the Game Master releases the claim");
    let mut conn = state.db_pool.get().unwrap();
    assert_eq!(reaches(&mut conn, connection), 0);
}

#[test]
fn the_sweep_revokes_idle_connections_and_prunes_old_calls() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().unwrap();
    let user = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    insert_test_world_member(&mut conn, world, user, "Owner");
    let connection = connect(&mut conn, user, world, Perspective::GameMaster, None);
    let now = Utc::now();
    for at in [now - KEEP_CALLS - Duration::days(1), now] {
        diesel::insert_into(assistant_calls::table)
            .values((
                assistant_calls::connection_id.eq(connection),
                assistant_calls::tool.eq("t"),
                assistant_calls::outcome.eq("ok"),
                assistant_calls::duration_ms.eq(1),
                assistant_calls::bytes_in.eq(0),
                assistant_calls::bytes_out.eq(0),
                assistant_calls::at.eq(at),
            ))
            .execute(&mut conn)
            .unwrap();
    }
    sweep(&mut conn, now).unwrap();
    assert_eq!(reason(&mut conn, connection), None, "used recently");
    let calls: i64 = assistant_calls::table
        .filter(assistant_calls::connection_id.eq(connection))
        .count()
        .get_result(&mut conn)
        .unwrap();
    assert_eq!(calls, 1, "the old call went");

    // Backdated rather than swept from the future: the sweep is global, and
    // a future sweep would end every other test's connections too.
    diesel::update(assistant_connections::table.find(connection))
        .set(
            assistant_connections::last_used_at
                .eq(now - crate::mcp::grant::IDLE_LIMIT - Duration::days(1)),
        )
        .execute(&mut conn)
        .unwrap();
    sweep(&mut conn, now).unwrap();
    assert_eq!(reason(&mut conn, connection).as_deref(), Some("idle"));
}
