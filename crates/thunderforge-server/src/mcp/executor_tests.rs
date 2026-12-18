//! T022: the executor runs a call as the person, never as an administrator,
//! passes the schema's errors through in its own words, refuses before it
//! runs what it must, and audits every call.

use std::collections::BTreeSet;

use async_graphql::{Context, EmptySubscription, MergedObject, Object, Schema, SimpleObject};
use serde_json::{Value, json};
use thunderforge_mcp::server::ToolError;
use thunderforge_mcp::{McpSurface, build_request};
use uuid::Uuid;

use super::{Call, ThunderForgeExecutor};
use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::queries::lore::LoreQuery;
use crate::mcp::directive::mcp;
use crate::mcp::grant::{McpGrant, Perspective, WorldGrant};
use crate::mcp::rate::ToolLimits;
use crate::test_support::pg::{
    TestDb, insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;

/// Fields that show what a resolver was given.
#[derive(Default)]
struct ProbeQuery;

#[Object]
impl ProbeQuery {
    /// Whether the resolver was told the caller is a site administrator.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn probe_is_admin(&self, ctx: &Context<'_>, world_id: Uuid) -> bool {
        let _ = world_id;
        ctx.data_unchecked::<AuthenticatedUser>().is_admin
    }

    /// Always fails, in the app's words.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn probe_fails(&self, world_id: Uuid) -> async_graphql::Result<bool> {
        let _ = world_id;
        Err("The dragon is asleep; try again at dawn.".into())
    }
}

#[derive(MergedObject, Default)]
struct TestQuery(LoreQuery, ProbeQuery);

#[derive(SimpleObject)]
struct Written {
    id: Uuid,
    /// As on real content: resolved before the executor records the tag.
    ai_assisted: Option<crate::mcp::ai_tag::AiAssistedTag>,
}

/// A write an assistant may make, standing in for `createLoreEntry`.
#[derive(Default)]
struct ProbeMutation;

#[Object]
impl ProbeMutation {
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn probe_write_lore(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> async_graphql::Result<Written> {
        let user = ctx.data_unchecked::<AuthenticatedUser>().user_id;
        let mut conn = test_db();
        Ok(Written {
            id: insert_test_lore_entry(&mut conn, world_id, user),
            ai_assisted: None,
        })
    }

    /// Stands in for `updateActor`: answers more than an id, as it does.
    #[graphql(directive = mcp::apply("characters:write".to_owned(), Some("actor".to_owned())))]
    async fn probe_write_actor(&self, actor_id: Uuid) -> WrittenActor {
        WrittenActor {
            id: actor_id,
            gm_notes: "The heir, in hiding.".to_owned(),
        }
    }
}

#[derive(SimpleObject)]
struct WrittenActor {
    id: Uuid,
    gm_notes: String,
}

type TestSchema = Schema<TestQuery, ProbeMutation, EmptySubscription>;

fn schema() -> TestSchema {
    Schema::build(TestQuery::default(), ProbeMutation, EmptySubscription)
        .data(test_app_state())
        .finish()
}

struct Table {
    user: Uuid,
    world: Uuid,
    other_world: Uuid,
    grant: McpGrant,
}

/// A Game Master's world in the grant, a second world of theirs outside it.
fn table(conn: &mut TestDb, admin: bool) -> Table {
    let user = insert_test_user(conn);
    if admin {
        conn.run(move |c| {
            Box::pin(async move {
                sqlx::query!("UPDATE users SET is_admin = true WHERE id = $1", user)
                    .execute(c)
                    .await
                    .unwrap();
            })
        });
    }
    let world = insert_test_world(conn, user);
    insert_test_world_member(conn, world, user, "Owner");
    insert_test_lore_entry(conn, world, user);
    let other_world = insert_test_world(conn, user);
    insert_test_world_member(conn, other_world, user, "Owner");

    let connection = conn.run(move |c| {
        Box::pin(async move {
            let client = sqlx::query_scalar!(
                "INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
                 VALUES ($1, 'Test assistant', $2, 'dynamic') RETURNING id",
                format!("test-{}", Uuid::new_v4()),
                &["http://localhost/cb".to_owned()] as &[String],
            )
            .fetch_one(&mut *c)
            .await
            .unwrap();
            sqlx::query_scalar!(
                "INSERT INTO assistant_connections
                   (user_id, client_id, client_name, scopes, last_used_at, created_by, updated_by)
                 VALUES ($1, $2, 'Test assistant', $3, $4, $1, $1) RETURNING id",
                user,
                client,
                &["world:read".to_owned()] as &[String],
                chrono::Utc::now() - chrono::Duration::days(3),
            )
            .fetch_one(&mut *c)
            .await
            .unwrap()
        })
    });

    Table {
        user,
        world,
        other_world,
        grant: McpGrant {
            connection_id: connection,
            user_id: user,
            client_name: "Test assistant".into(),
            scopes: BTreeSet::from(["world:read".to_owned()]),
            worlds: vec![WorldGrant {
                world_id: world,
                perspective: Perspective::GameMaster,
                actor_id: None,
            }],
        },
    }
}

fn executor() -> ThunderForgeExecutor<TestSchema> {
    ThunderForgeExecutor::new(test_app_state(), schema()).with_switch(true)
}

async fn call(
    executor: &ThunderForgeExecutor<TestSchema>,
    grant: &McpGrant,
    tool: &str,
    args: Value,
) -> Result<Value, ToolError> {
    let surface = McpSurface::from_sdl(&schema().sdl()).unwrap();
    let tool = surface.tool(tool).expect("the tool exists").clone();
    let Value::Object(arguments) = args else {
        panic!("arguments are an object")
    };
    let request = build_request(&tool, &arguments).unwrap();
    executor
        .run(Call {
            grant,
            tool: &tool,
            arguments: &arguments,
            request,
        })
        .await
}

fn conn() -> TestDb {
    test_db()
}

#[tokio::test]
async fn a_read_answers_what_the_schema_answers_for_the_person() {
    let t = table(&mut conn(), false);
    let got = call(
        &executor(),
        &t.grant,
        "worldLoreEntries",
        json!({ "worldId": t.world.to_string() }),
    )
    .await
    .expect("the call runs");

    let surface = McpSurface::from_sdl(&schema().sdl()).unwrap();
    let tool = surface.tool("worldLoreEntries").unwrap();
    let Value::Object(args) = json!({ "worldId": t.world.to_string() }) else {
        unreachable!()
    };
    let request = build_request(tool, &args).unwrap();
    let direct = schema()
        .execute(
            async_graphql::Request::new(request.query)
                .variables(async_graphql::Variables::from_json(Value::Object(
                    request.variables,
                )))
                .data(AuthenticatedUser {
                    user_id: t.user,
                    session_id: Uuid::now_v7(),
                    expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
                    is_admin: false,
                    role: "user".into(),
                    disabled: false,
                }),
        )
        .await;
    assert!(direct.errors.is_empty(), "{:?}", direct.errors);
    assert_eq!(got, direct.data.into_json().unwrap());
    assert_eq!(got["worldLoreEntries"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn a_site_administrator_is_a_member_here() {
    let t = table(&mut conn(), true);
    let got = call(
        &executor(),
        &t.grant,
        "probeIsAdmin",
        json!({ "worldId": t.world.to_string() }),
    )
    .await
    .expect("the call runs");
    assert_eq!(got["probeIsAdmin"], json!(false));
}

#[tokio::test]
async fn the_schemas_errors_pass_through_in_its_words() {
    let t = table(&mut conn(), false);
    let err = call(
        &executor(),
        &t.grant,
        "probeFails",
        json!({ "worldId": t.world.to_string() }),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err,
        ToolError::GraphQl(vec!["The dragon is asleep; try again at dawn.".into()])
    );
}

#[tokio::test]
async fn a_world_outside_the_grant_is_refused_before_it_runs() {
    let t = table(&mut conn(), false);
    let err = call(
        &executor(),
        &t.grant,
        "worldLoreEntries",
        json!({ "worldId": t.other_world.to_string() }),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err,
        ToolError::Refused(format!(
            "refused: {} is not one of this connection's worlds",
            t.other_world
        ))
    );
}

#[tokio::test]
async fn nothing_runs_while_the_switch_is_off() {
    let t = table(&mut conn(), false);
    let off = ThunderForgeExecutor::new(test_app_state(), schema()).with_switch(false);
    let err = call(
        &off,
        &t.grant,
        "worldLoreEntries",
        json!({ "worldId": t.world.to_string() }),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ToolError::Refused(_)), "{err:?}");
}

#[tokio::test]
async fn a_scope_not_granted_is_refused() {
    let mut t = table(&mut conn(), false);
    t.grant.scopes = BTreeSet::from(["lore:write".to_owned()]);
    let err = call(
        &executor(),
        &t.grant,
        "worldLoreEntries",
        json!({ "worldId": t.world.to_string() }),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err,
        ToolError::Refused("refused: this connection was not granted `world:read`".into())
    );
}

#[tokio::test]
async fn too_many_calls_are_refused() {
    let t = table(&mut conn(), false);
    let tight = executor().with_rate(ToolLimits::uniform(1.0, 1.0));
    let args = json!({ "worldId": t.world.to_string() });
    call(&tight, &t.grant, "worldLoreEntries", args.clone())
        .await
        .expect("the first call runs");
    let err = call(&tight, &t.grant, "worldLoreEntries", args)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ToolError::Refused(text) if text.contains("too many calls")),
        "{err:?}"
    );
}

#[tokio::test]
async fn every_call_is_audited_and_keeps_the_connection_alive() {
    let t = table(&mut conn(), false);
    let ex = executor();
    call(
        &ex,
        &t.grant,
        "worldLoreEntries",
        json!({ "worldId": t.world.to_string() }),
    )
    .await
    .unwrap();
    let _ = call(
        &ex,
        &t.grant,
        "worldLoreEntries",
        json!({ "worldId": t.other_world.to_string() }),
    )
    .await;

    let pg = test_app_state().pg;
    let outcomes: Vec<(String, String)> = sqlx::query!(
        "SELECT tool, outcome FROM assistant_calls WHERE connection_id = $1 ORDER BY id ASC",
        t.grant.connection_id,
    )
    .fetch_all(&pg)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.tool, r.outcome))
    .collect();
    assert_eq!(
        outcomes,
        vec![
            ("worldLoreEntries".to_owned(), "ok".to_owned()),
            ("worldLoreEntries".to_owned(), "refused".to_owned()),
        ]
    );
    let last_used: chrono::DateTime<chrono::Utc> = sqlx::query_scalar!(
        "SELECT last_used_at FROM assistant_connections WHERE id = $1",
        t.grant.connection_id,
    )
    .fetch_one(&pg)
    .await
    .unwrap();
    assert!(chrono::Utc::now() - last_used < chrono::Duration::minutes(1));
}

#[tokio::test]
async fn a_write_is_tagged_recorded_and_announced() {
    let pg = test_app_state().pg;
    let mut conn = conn();
    let table = table(&mut conn, false);
    let mut grant = table.grant.clone();
    grant.scopes.insert("lore:write".to_owned());

    let result = call(
        &executor(),
        &grant,
        "probeWriteLore",
        json!({ "worldId": table.world }),
    )
    .await
    .expect("the write runs");
    let id: Uuid = serde_json::from_value(result["probeWriteLore"]["id"].clone()).unwrap();
    // The answer carries the tag the write just made, not the null the
    // resolver saw before it existed.
    assert_eq!(
        result["probeWriteLore"]["aiAssisted"]["client"],
        "Test assistant"
    );

    let (client, world): (String, Option<Uuid>) = sqlx::query!(
        "SELECT client_name, world_id FROM content_ai_provenance
         WHERE kind = 'lore_entry' AND content_id = $1",
        id,
    )
    .fetch_one(&pg)
    .await
    .map(|r| (r.client_name, r.world_id))
    .expect("the content is tagged");
    assert_eq!(
        (client.as_str(), world),
        ("Test assistant", Some(table.world))
    );
    let (tool, connection, event): (String, Option<Uuid>, Option<i64>) = sqlx::query!(
        "SELECT tool, connection_id, world_event_id FROM content_ai_writes
         WHERE content_id = $1 LIMIT 1",
        id,
    )
    .fetch_one(&pg)
    .await
    .map(|r| (r.tool, r.connection_id, r.world_event_id))
    .expect("the write is recorded");
    assert_eq!(tool, "probeWriteLore");
    assert_eq!(connection, Some(grant.connection_id));
    let code: i32 = sqlx::query_scalar!(
        "SELECT event_code FROM world_events WHERE id = $1",
        event.expect("an event"),
    )
    .fetch_one(&pg)
    .await
    .unwrap();
    assert_eq!(code, crate::world_events::EVENT_CODE_ASSISTANT_WROTE);
}

#[tokio::test]
async fn a_refused_write_records_nothing() {
    let pg = test_app_state().pg;
    let mut conn = conn();
    let table = table(&mut conn, false);
    let mut grant = table.grant.clone();
    grant.scopes.insert("lore:write".to_owned());
    let before: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM content_ai_writes WHERE user_id = $1"#,
        table.user,
    )
    .fetch_one(&pg)
    .await
    .unwrap();
    let refused = call(
        &executor(),
        &grant,
        "probeWriteLore",
        json!({ "worldId": table.other_world }),
    )
    .await;
    assert!(matches!(refused, Err(ToolError::Refused(_))));
    let after: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM content_ai_writes WHERE user_id = $1"#,
        table.user,
    )
    .fetch_one(&pg)
    .await
    .unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
async fn a_game_masters_character_write_answers_its_id_alone_and_is_tagged() {
    use crate::test_support::pg::{insert_test_actor, insert_test_scene};
    let pg = test_app_state().pg;
    let mut conn = conn();
    let table = table(&mut conn, false);
    let scene = insert_test_scene(&mut conn, table.world, table.user);
    let actor = insert_test_actor(&mut conn, table.world, scene, table.user);
    crate::graphql::assistants::set_capabilities(
        &mut crate::db::acquire(&pg).await.unwrap(),
        table.world,
        table.user,
        crate::mcp::grant::WorldCapabilities::from_flags(false, false, true, true),
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let mut grant = table.grant.clone();
    grant.scopes.insert("characters:write".to_owned());
    grant.worlds = vec![WorldGrant {
        world_id: table.world,
        perspective: Perspective::Character,
        actor_id: Some(actor),
    }];

    let result = call(
        &executor(),
        &grant,
        "probeWriteActor",
        json!({ "actorId": actor }),
    )
    .await
    .expect("the write runs");
    assert_eq!(result, json!({ "id": actor, "written": true }));
    let tagged: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM content_ai_provenance
           WHERE kind = 'actor' AND content_id = $1"#,
        actor,
    )
    .fetch_one(&pg)
    .await
    .unwrap();
    assert_eq!(tagged, 1, "tagged for the Game Master");

    // Another actor in the world is refused before anything runs.
    let npc = insert_test_actor(&mut conn, table.world, scene, table.user);
    let refused = call(
        &executor(),
        &grant,
        "probeWriteActor",
        json!({ "actorId": npc }),
    )
    .await
    .unwrap_err();
    assert!(matches!(&refused, ToolError::Refused(t) if t.contains("only its own character")));
}

/// Spec 107 T082 (R13): a call's span carries the tool's name and the
/// outcome, both on the anonymous tier's list, and nothing else: no world,
/// person, connection or argument.
#[tokio::test]
async fn a_calls_span_names_the_tool_and_outcome_and_nothing_more() {
    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing_subscriber::layer::{Context as LayerContext, Layer, SubscriberExt};

    type Fields = Vec<(String, String)>;
    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<(&'static str, Fields)>>>);
    struct Collect<'a>(&'a mut Fields);
    impl Visit for Collect<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.0.push((field.name().to_owned(), format!("{value:?}")));
        }
        fn record_str(&mut self, field: &Field, value: &str) {
            self.0.push((field.name().to_owned(), value.to_owned()));
        }
    }
    impl<S: tracing::Subscriber> Layer<S> for Capture {
        fn on_new_span(
            &self,
            attrs: &tracing::span::Attributes<'_>,
            _: &tracing::span::Id,
            _: LayerContext<'_, S>,
        ) {
            let mut fields = Vec::new();
            attrs.record(&mut Collect(&mut fields));
            self.0
                .lock()
                .unwrap()
                .push((attrs.metadata().name(), fields));
        }
        fn on_record(
            &self,
            _: &tracing::span::Id,
            values: &tracing::span::Record<'_>,
            _: LayerContext<'_, S>,
        ) {
            let mut all = self.0.lock().unwrap();
            if let Some((_, fields)) = all.iter_mut().rev().find(|(n, _)| *n == "mcp.tool_call") {
                values.record(&mut Collect(fields));
            }
        }
    }

    let t = table(&mut conn(), false);
    let capture = Capture::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(capture.clone()));
    // The callsite interest cache and the global level filter are shared by
    // every test in the binary. Another test, running alongside without a
    // subscriber or dropping its own, can leave the span's callsite cached as
    // never wanted at the moment this call makes it, and then no span reaches
    // this subscriber at all. That is a race between tests, not a property
    // of the call, so a call that produced no span is made again (a few
    // times, after rebuilding the cache); what the span carries is asserted
    // only on a call that produced one.
    for _ in 0..5 {
        capture.0.lock().unwrap().clear();
        tracing::callsite::rebuild_interest_cache();
        call(
            &executor(),
            &t.grant,
            "worldLoreEntries",
            json!({ "worldId": t.world.to_string() }),
        )
        .await
        .expect("the call runs");
        if capture
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|(n, _)| *n == "mcp.tool_call")
        {
            break;
        }
    }

    let all = capture.0.lock().unwrap();
    let spans: Vec<_> = all.iter().filter(|(n, _)| *n == "mcp.tool_call").collect();
    assert_eq!(spans.len(), 1, "one span per call");
    let fields = &spans[0].1;
    let keys: BTreeSet<&str> = fields.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, BTreeSet::from(["outcome", "tool"]));
    for key in &keys {
        assert!(
            thunderforge_telemetry_policy::ANONYMOUS_SPAN_ATTRIBUTES.contains(key),
            "{key} is not on the anonymous tier's list"
        );
    }
    assert!(fields.contains(&("tool".into(), "worldLoreEntries".into())));
    assert!(fields.contains(&("outcome".into(), "ok".into())));
    for (_, value) in fields {
        for id in [t.world, t.user, t.grant.connection_id] {
            assert!(!value.contains(&id.to_string()), "an id in {value}");
        }
    }
}

/// The OAuth counter's endpoint label comes from a fixed set, never the
/// path as sent.
#[test]
fn an_oauth_endpoint_is_one_of_a_fixed_set() {
    use crate::mcp::oauth::http::endpoint_of;
    assert_eq!(endpoint_of("/oauth/token"), "token");
    assert_eq!(endpoint_of("/oauth/authorize"), "authorize");
    assert_eq!(endpoint_of("/oauth/register"), "register");
    assert_eq!(endpoint_of("/oauth/revoke"), "revoke");
    assert_eq!(
        endpoint_of(&format!("/oauth/token/{}", Uuid::now_v7())),
        "metadata"
    );
}
