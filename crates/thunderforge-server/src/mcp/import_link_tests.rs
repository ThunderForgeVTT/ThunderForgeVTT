//! Spec 107 T076: an import link works only through an assistant with
//! `source:write`, for its person alone, once, for 30 minutes; the book it
//! leads to is recorded on it and counts in the connection's usage.

use std::collections::BTreeSet;

use async_graphql::{EmptySubscription, Schema};
use chrono::{Duration, Utc};
use serde_json::{Map, Value, json};

use super::*;
use crate::compendium::store::{self, NewBook};
use crate::content::{Entry, NameState};
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldGrant};
use crate::mcp::oauth::store::{ApprovedWorld, AuthorizeRequest, Registration};
use crate::mcp::oauth::store_pg as oauth;
use crate::mcp::tools::server::ToolError;
use crate::mcp::tools::{McpSurface, build_request};
use crate::test_support::pg::{TestDb, insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;

const RESOURCE: &str = "https://vtt.example/mcp";
const REDIRECT: &str = "http://127.0.0.1:33418/callback";

/// A live connection of `user` to `world`, as its Game Master.
async fn connect(conn: &mut PgConnection, user: Uuid, world: Uuid) -> Uuid {
    let now = Utc::now();
    let client = oauth::register_pg(
        conn,
        &Registration {
            client_name: Some("Claude".into()),
            redirect_uris: vec![REDIRECT.into()],
            ..Registration::default()
        },
    )
    .await
    .unwrap();
    let client = oauth::find_client_pg(conn, &client.client_id)
        .await
        .unwrap()
        .unwrap();
    let ask = AuthorizeRequest {
        response_type: Some("code".into()),
        client_id: Some(client.client_id.clone()),
        redirect_uri: Some(REDIRECT.into()),
        code_challenge: Some("x".repeat(43)),
        code_challenge_method: Some("S256".into()),
        scope: Some("world:read source:write".into()),
        resource: Some(RESOURCE.into()),
        ..AuthorizeRequest::default()
    };
    let id = oauth::begin_pg(conn, &client, &ask, RESOURCE, now)
        .await
        .unwrap();
    let request = oauth::open_request_pg(conn, id, user, now)
        .await
        .unwrap()
        .unwrap();
    oauth::approve_pg(
        conn,
        &request,
        user,
        &[ApprovedWorld {
            world_id: world,
            perspective: Perspective::GameMaster,
            actor_id: None,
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
    .fetch_one(conn)
    .await
    .unwrap()
}

async fn book(conn: &mut PgConnection, owner: Uuid) -> Uuid {
    store::import_book_pg(
        conn,
        owner,
        NewBook {
            book_title: "The Abbey".to_string(),
            source_hash: format!("{:0>64}", Uuid::now_v7().simple()),
            system_id: "test-system".to_string(),
            parser_version: "reader-test".to_string(),
            page_count: 12,
            silent_page_count: 0,
        },
        &[Entry {
            kind: "creature".to_string(),
            name: "Ghoul".to_string(),
            name_state: NameState::Clear,
            page: 3,
            values: Default::default(),
            text: Some("It waits in the crypt beneath the chapel.".to_string()),
            suspect: false,
            extras: None,
        }],
    )
    .await
    .unwrap()
    .id
}

struct Table {
    gm: Uuid,
    world: Uuid,
    connection: Uuid,
}

async fn table(conn: &mut PgConnection, db: &mut TestDb) -> Table {
    let gm = insert_test_user(db);
    let world = insert_test_world(db, gm);
    let connection = connect(conn, gm, world).await;
    Table {
        gm,
        world,
        connection,
    }
}

#[tokio::test]
async fn a_link_opens_once_for_its_person_within_half_an_hour() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut conn, &mut db).await;
    let stranger = insert_test_user(&mut db);
    let now = Utc::now();

    let (token, expires_at) = issue(&mut conn, t.connection, t.gm, t.world, now)
        .await
        .unwrap();
    assert_eq!(expires_at, now + LIFETIME);

    assert_eq!(
        redeem(&mut conn, &token, stranger, now).await.unwrap(),
        Err(Refusal::Unknown),
        "another person's session learns nothing"
    );
    let opened = redeem(&mut conn, &token, t.gm, now).await.unwrap().unwrap();
    assert_eq!(opened.world_id, t.world);
    assert_eq!(
        redeem(&mut conn, &token, t.gm, now).await.unwrap(),
        Err(Refusal::Used)
    );
    assert_eq!(
        redeem(&mut conn, "not-a-token", t.gm, now).await.unwrap(),
        Err(Refusal::Unknown)
    );

    let (late, _) = issue(&mut conn, t.connection, t.gm, t.world, now)
        .await
        .unwrap();
    assert_eq!(
        redeem(
            &mut conn,
            &late,
            t.gm,
            now + LIFETIME + Duration::seconds(1)
        )
        .await
        .unwrap(),
        Err(Refusal::Expired)
    );
}

#[tokio::test]
async fn the_book_it_led_to_is_recorded_once_and_counts_in_usage() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut conn, &mut db).await;
    let now = Utc::now();
    let before = crate::graphql::assistants::usage(&mut conn, t.connection, now)
        .await
        .unwrap();

    let (token, _) = issue(&mut conn, t.connection, t.gm, t.world, now)
        .await
        .unwrap();
    let abbey = book(&mut conn, t.gm).await;
    assert!(
        !attribute(&mut conn, &token, t.gm, abbey).await.unwrap(),
        "not before the link is opened"
    );
    redeem(&mut conn, &token, t.gm, now).await.unwrap().unwrap();

    let other = insert_test_user(&mut db);
    let someone_elses = book(&mut conn, other).await;
    assert!(
        !attribute(&mut conn, &token, t.gm, someone_elses)
            .await
            .unwrap()
    );
    assert!(attribute(&mut conn, &token, t.gm, abbey).await.unwrap());
    assert!(
        !attribute(&mut conn, &token, t.gm, abbey).await.unwrap(),
        "once"
    );

    let recorded = sqlx::query!(
        "SELECT compendium_id, bytes FROM assistant_import_links WHERE token_hash = $1",
        hash_secret(&token),
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let recorded = (recorded.compendium_id, recorded.bytes);
    assert_eq!(recorded.0, Some(abbey));
    let bytes = recorded.1.unwrap();
    assert!(bytes > "It waits in the crypt beneath the chapel.".len() as i64);

    let after = crate::graphql::assistants::usage(&mut conn, t.connection, now)
        .await
        .unwrap();
    assert_eq!(i64::from(after.bytes_written - before.bytes_written), bytes);
    assert_eq!(
        i64::from(after.this_month_bytes - before.this_month_bytes),
        bytes
    );
}

type FullSchema = Schema<QueryRoot, MutationRoot, EmptySubscription>;

fn schema() -> FullSchema {
    Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(test_app_state())
    .finish()
}

async fn ask(grant: &McpGrant, world: Uuid) -> Result<Value, ToolError> {
    let schema = schema();
    let surface = McpSurface::from_sdl(&schema.sdl()).unwrap();
    let tool = surface.tool("assistantImportLink").expect("a tool");
    assert_eq!(tool.scope, "source:write");
    let arguments: Map<String, Value> =
        serde_json::from_value(json!({ "worldId": world })).unwrap();
    let request = build_request(tool, &arguments).unwrap();
    ThunderForgeExecutor::new(test_app_state(), schema)
        .with_switch(true)
        .with_origin("https://vtt.example/")
        .run(Call {
            grant,
            tool,
            arguments: &arguments,
            request,
        })
        .await
}

#[tokio::test]
async fn only_an_assistant_with_source_write_asks_for_one_in_its_own_worlds() {
    let state = test_app_state();
    let mut db = test_db();
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let t = table(&mut conn, &mut db).await;
    let mut grant = McpGrant {
        connection_id: t.connection,
        user_id: t.gm,
        client_name: "Claude".into(),
        scopes: BTreeSet::from(["world:read".to_owned(), "source:write".to_owned()]),
        worlds: vec![WorldGrant {
            world_id: t.world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
    };

    let answered = ask(&grant, t.world).await.expect("issued");
    let url = answered["assistantImportLink"]["url"].as_str().unwrap();
    let prefix = "https://vtt.example/library?import=";
    assert!(url.starts_with(prefix), "{url}");
    assert!(url.ends_with(&format!("&world={}", t.world)), "{url}");
    let token = &url[prefix.len()..url.find('&').unwrap()];
    assert_eq!(
        redeem(&mut conn, token, t.gm, Utc::now())
            .await
            .unwrap()
            .unwrap()
            .world_id,
        t.world
    );

    let elsewhere = insert_test_world(&mut db, t.gm);
    assert!(matches!(
        ask(&grant, elsewhere).await,
        Err(ToolError::Refused(_))
    ));

    grant.scopes.remove("source:write");
    assert!(matches!(
        ask(&grant, t.world).await,
        Err(ToolError::Refused(_))
    ));

    // Not through a session: the link is the connection's.
    let request = async_graphql::Request::new(format!(
        "{{ assistantImportLink(worldId: \"{}\") {{ url }} }}",
        t.world
    ))
    .data(crate::auth_middleware::AuthenticatedUser {
        user_id: t.gm,
        session_id: Uuid::new_v4(),
        expires_at: Utc::now().naive_utc() + Duration::minutes(5),
        is_admin: false,
        role: "user".to_owned(),
        disabled: false,
    });
    let response = schema().execute(request).await;
    assert_eq!(
        response.errors[0].message,
        "Only an assistant asks for an import link."
    );
}
