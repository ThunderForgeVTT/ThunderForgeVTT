//! Spec 107 T059: connections end when what they stood on ends.

use chrono::{Duration, Utc};
use uuid::Uuid;

use super::*;
use crate::mcp::grant::Perspective;
use crate::mcp::oauth::store::{ApprovedWorld, AuthorizeRequest, Registration};
use crate::mcp::oauth::store_pg;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

const RESOURCE: &str = "https://vtt.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";

/// A live connection of `user` to `world` as `perspective`.
async fn connect(
    conn: &mut PgConnection,
    user: Uuid,
    world: Uuid,
    perspective: Perspective,
    actor_id: Option<Uuid>,
) -> Uuid {
    let now = Utc::now();
    let client = store_pg::register_pg(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .await
    .unwrap();
    let client = store_pg::find_client_pg(conn, &client.client_id)
        .await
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
    let id = store_pg::begin_pg(conn, &client, &ask, RESOURCE, now)
        .await
        .unwrap();
    let request = store_pg::open_request_pg(conn, id, user, now)
        .await
        .unwrap()
        .unwrap();
    store_pg::approve_pg(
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
    sqlx::query_scalar!(
        "SELECT id FROM assistant_connections WHERE user_id = $1
         ORDER BY created_at DESC LIMIT 1",
        user,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

async fn reason(conn: &mut PgConnection, connection: Uuid) -> Option<String> {
    sqlx::query_scalar!(
        "SELECT revoked_reason FROM assistant_connections WHERE id = $1",
        connection,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

async fn reaches(conn: &mut PgConnection, connection: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM assistant_connection_worlds WHERE connection_id = $1"#,
        connection,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn signing_out_everywhere_ends_every_connection() {
    let state = test_app_state();
    let (user, a, b) = {
        let mut db = test_db();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let user = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, user);
        insert_test_world_member(&mut db, world, user, "Owner");
        let a = connect(&mut conn, user, world, Perspective::GameMaster, None).await;
        let b = connect(&mut conn, user, world, Perspective::GameMaster, None).await;
        (user, a, b)
    };
    crate::auth::session_registry::end_all_sessions(&state, user)
        .await
        .unwrap();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    assert_eq!(
        reason(&mut conn, a).await.as_deref(),
        Some("signed_out_everywhere")
    );
    assert_eq!(
        reason(&mut conn, b).await.as_deref(),
        Some("signed_out_everywhere")
    );
}

#[tokio::test]
async fn revoking_all_keeps_the_first_reason_and_spares_others() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (user, other) = (insert_test_user(&mut db), insert_test_user(&mut db));
    let world = insert_test_world(&mut db, user);
    insert_test_world_member(&mut db, world, user, "Owner");
    insert_test_world_member(&mut db, world, other, "GM");
    let mine = connect(&mut conn, user, world, Perspective::GameMaster, None).await;
    let theirs = connect(&mut conn, other, world, Perspective::GameMaster, None).await;
    assert_eq!(
        revoke_all(&mut conn, user, "password_changed", Utc::now())
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        revoke_all(&mut conn, user, "suspended", Utc::now())
            .await
            .unwrap(),
        0,
        "already ended"
    );
    assert_eq!(
        reason(&mut conn, mine).await.as_deref(),
        Some("password_changed")
    );
    assert_eq!(reason(&mut conn, theirs).await, None);
}

#[tokio::test]
async fn deleting_the_account_deletes_its_connections() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "GM");
    let connection = connect(&mut conn, player, world, Perspective::GameMaster, None).await;
    sqlx::query!("DELETE FROM world_members WHERE user_id = $1", player)
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::query!("DELETE FROM users WHERE id = $1", player)
        .execute(&mut *conn)
        .await
        .unwrap();
    let left = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM assistant_connections WHERE id = $1"#,
        connection,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn removing_a_member_takes_their_connections_out_of_that_world() {
    let state = test_app_state();
    let (owner, gm, world, connection) = {
        let mut db = test_db();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let owner = insert_test_user(&mut db);
        let gm = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, owner);
        insert_test_world_member(&mut db, world, owner, "Owner");
        insert_test_world_member(&mut db, world, gm, "GM");
        let connection = connect(&mut conn, gm, world, Perspective::GameMaster, None).await;
        (owner, gm, world, connection)
    };
    crate::graphql::mutations_invites::remove_member_impl(&state, owner, world, gm)
        .await
        .unwrap();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    assert_eq!(reaches(&mut conn, connection).await, 0);
    assert_eq!(
        reason(&mut conn, connection).await,
        None,
        "the connection itself stays, reaching nothing here"
    );
}

#[tokio::test]
async fn unclaiming_a_character_takes_connections_as_it() {
    let state = test_app_state();
    let (gm, actor, connection) = {
        let mut db = test_db();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let gm = insert_test_user(&mut db);
        let player = insert_test_user(&mut db);
        let world = insert_test_world(&mut db, gm);
        insert_test_world_member(&mut db, world, gm, "Owner");
        insert_test_world_member(&mut db, world, player, "Player");
        let scene = insert_test_scene(&mut db, world, gm);
        let actor = insert_test_actor(&mut db, world, scene, gm);
        let member = sqlx::query_scalar!(
            "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
            world,
            player,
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
        .await
        .unwrap();
        let connection = connect(
            &mut conn,
            player,
            world,
            Perspective::Character,
            Some(actor),
        )
        .await;
        (gm, actor, connection)
    };
    crate::graphql::mutations_actor_claims::unclaim_actor_impl(&state, gm, false, actor, None)
        .await
        .expect("the Game Master releases the claim");
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    assert_eq!(reaches(&mut conn, connection).await, 0);
}

#[tokio::test]
async fn the_sweep_revokes_idle_connections_and_prunes_old_calls() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    insert_test_world_member(&mut db, world, user, "Owner");
    let connection = connect(&mut conn, user, world, Perspective::GameMaster, None).await;
    let now = Utc::now();
    for at in [now - KEEP_CALLS - Duration::days(1), now] {
        sqlx::query!(
            "INSERT INTO assistant_calls
               (connection_id, tool, outcome, duration_ms, bytes_in, bytes_out, at)
             VALUES ($1, 't', 'ok', 1, 0, 0, $2)",
            connection,
            at,
        )
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    sweep(&mut conn, now).await.unwrap();
    assert_eq!(reason(&mut conn, connection).await, None, "used recently");
    let calls = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM assistant_calls WHERE connection_id = $1"#,
        connection,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(calls, 1, "the old call went");

    // Backdated rather than swept from the future: the sweep is global, and
    // a future sweep would end every other test's connections too.
    sqlx::query!(
        "UPDATE assistant_connections SET last_used_at = $1 WHERE id = $2",
        now - crate::mcp::grant::IDLE_LIMIT - Duration::days(1),
        connection,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sweep(&mut conn, now).await.unwrap();
    assert_eq!(reason(&mut conn, connection).await.as_deref(), Some("idle"));
}
