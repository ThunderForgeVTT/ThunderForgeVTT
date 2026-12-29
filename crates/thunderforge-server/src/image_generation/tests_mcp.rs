//! Spec 112 US3 (T041): an assistant asks for a picture through the MCP
//! executor, follows it and uses it, under the same rules as the person.
//! A child of `tests`, for its helpers.

use std::collections::BTreeSet;

use async_graphql::{EmptySubscription, Schema};
use serde_json::Map;
use sqlx::PgConnection;

use super::*;
use crate::graphql::{MutationRoot, QueryRoot};
use crate::mcp::executor::{Call, ThunderForgeExecutor};
use crate::mcp::grant::{McpGrant, Perspective, WorldGrant};
use crate::mcp::oauth::store::{ApprovedWorld, AuthorizeRequest, Registration};
use crate::mcp::oauth::store_pg as oauth;
use crate::mcp::tools::{McpSurface, build_request};
use crate::test_support::pg::{
    insert_test_lore_entry, insert_test_scene_named, insert_test_world_member,
};

const ORIGIN: &str = "https://vtt.example";
pub(crate) const SCOPES: &str = "world:read images:generate";

/// A live connection of `user` to `world`, approved with `scopes`.
pub(crate) async fn connect(
    conn: &mut PgConnection,
    user: Uuid,
    world: Uuid,
    scopes: &str,
    perspective: Perspective,
    actor_id: Option<Uuid>,
) -> McpGrant {
    const REDIRECT: &str = "http://127.0.0.1:33418/callback";
    let resource = format!("{ORIGIN}/mcp");
    let now = chrono::Utc::now();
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
        scope: Some(scopes.into()),
        resource: Some(resource.clone()),
        ..AuthorizeRequest::default()
    };
    let id = oauth::begin_pg(conn, &client, &ask, &resource, now)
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
            perspective,
            actor_id,
        }],
        &request.scopes(),
        now,
    )
    .await
    .unwrap();
    let connection_id = sqlx::query_scalar!(
        "SELECT id FROM assistant_connections WHERE user_id = $1
         ORDER BY created_at DESC LIMIT 1",
        user,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    McpGrant {
        connection_id,
        user_id: user,
        client_name: "Claude".into(),
        scopes: scopes
            .split(' ')
            .map(str::to_owned)
            .collect::<BTreeSet<_>>(),
        worlds: vec![WorldGrant {
            world_id: world,
            perspective,
            actor_id,
        }],
    }
}

pub(crate) fn schema(state: &AppState) -> Schema<QueryRoot, MutationRoot, EmptySubscription> {
    Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(state.clone())
    .finish()
}

/// Calls `name` as an assistant would: `Ok` with its answer, or `Err` with
/// the words the assistant is given.
pub(crate) async fn tool(
    state: &AppState,
    grant: &McpGrant,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    let schema = schema(state);
    let surface = McpSurface::from_sdl(&schema.sdl()).unwrap();
    let tool = surface.tool(name).expect("a tool");
    let arguments: Map<String, Value> = serde_json::from_value(args).unwrap();
    let request = build_request(tool, &arguments).unwrap();
    ThunderForgeExecutor::new(state.clone(), schema)
        .with_switch(true)
        .with_origin(&format!("{ORIGIN}/"))
        .run(Call {
            grant,
            tool,
            arguments: &arguments,
            request,
        })
        .await
        .map_err(|e| format!("{e:?}"))
}

fn generate(kind: &str, id: Uuid, role: Option<&str>, prompt: &str) -> Value {
    json!({ "input": { "target": { "kind": kind, "id": id, "role": role }, "prompt": prompt } })
}

/// The worker side: claim the one waiting job and send its picture.
pub(crate) async fn make_it(state: &AppState, key: &str) {
    let (_, body) = call(state, "POST", "/local-ai/claim", Some(key), json!({})).await;
    let url = body["job"]["upload"]["url"]
        .as_str()
        .expect("a job")
        .to_owned();
    let (status, body) = put_picture(state, &url, "image/png", tiny_png_bytes()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[test]
fn an_assistant_asks_follows_and_uses_a_picture_as_its_person() {
    with(&on(), || async {
        let t = table();
        let grant = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            connect(
                &mut conn,
                t.gm,
                t.world,
                SCOPES,
                Perspective::GameMaster,
                None,
            )
            .await
        };

        // Nothing connected: the assistant is told how to connect one.
        let e = tool(
            &t.state,
            &grant,
            "generateImage",
            generate("ACTOR", t.actor, Some("portrait"), "a knight"),
        )
        .await
        .unwrap_err();
        assert!(e.contains("Profile → Connections"), "{e}");

        let (_, key) = connected_key(&t.state, t.gm).await;
        let asked = tool(
            &t.state,
            &grant,
            "generateImage",
            generate("ACTOR", t.actor, Some("portrait"), "a knight"),
        )
        .await
        .unwrap();
        let job_id: Uuid = serde_json::from_value(asked["generateImage"]["id"].clone()).unwrap();
        assert_eq!(asked["generateImage"]["state"], "WAITING");

        // Busy: the words say when to try again.
        let e = tool(
            &t.state,
            &grant,
            "generateImage",
            generate("ACTOR", t.actor, Some("token"), "a token"),
        )
        .await
        .unwrap_err();
        assert!(e.contains("try again in 10 seconds"), "{e}");

        // waitSeconds answers after the wait when nothing changes...
        let started = std::time::Instant::now();
        let seen = tool(
            &t.state,
            &grant,
            "imageGenerationJob",
            json!({ "id": job_id, "waitSeconds": 1 }),
        )
        .await
        .unwrap();
        assert_eq!(seen["imageGenerationJob"]["state"], "WAITING");
        assert!(started.elapsed() >= Duration::from_millis(900));

        // ...and as soon as it does.
        let state = t.state.clone();
        let worker = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            make_it(&state, &key).await;
        });
        let started = std::time::Instant::now();
        let mut seen = tool(
            &t.state,
            &grant,
            "imageGenerationJob",
            json!({ "id": job_id, "waitSeconds": 20 }),
        )
        .await
        .unwrap();
        // The claim is one change and the picture the next.
        while seen["imageGenerationJob"]["state"] != "FINISHED" {
            seen = tool(
                &t.state,
                &grant,
                "imageGenerationJob",
                json!({ "id": job_id, "waitSeconds": 20 }),
            )
            .await
            .unwrap();
        }
        let took = started.elapsed();
        assert!(took < Duration::from_secs(15), "took {took:?}");
        worker.await.unwrap();

        let used = tool(
            &t.state,
            &grant,
            "acceptGeneratedImage",
            json!({ "jobId": job_id }),
        )
        .await
        .unwrap();
        assert_eq!(used["acceptGeneratedImage"]["attached"], true);
        let job = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            jobs::load(&mut conn, job_id).await.unwrap().unwrap()
        };
        assert_eq!(job.state, jobs::ACCEPTED);
        assert_eq!(job.assistant_client.as_deref(), Some("Claude"));
    });
}

#[test]
fn without_the_scope_or_the_flag_an_assistant_makes_nothing() {
    with(&on(), || async {
        let t = table();
        let (_, _key) = connected_key(&t.state, t.gm).await;
        let grant = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            connect(
                &mut conn,
                t.gm,
                t.world,
                "world:read",
                Perspective::GameMaster,
                None,
            )
            .await
        };
        // Not offered (the mount lists a tool only for its scope), and
        // refused if called anyway.
        let surface = McpSurface::from_sdl(&schema(&t.state).sdl()).unwrap();
        for name in [
            "generateImage",
            "imageGenerationJob",
            "acceptGeneratedImage",
        ] {
            let tool = surface.tool(name).expect("a tool");
            assert_eq!(tool.scope, "images:generate", "{name}");
            assert!(!grant.scopes.contains(&tool.scope));
        }
        let e = tool(
            &t.state,
            &grant,
            "generateImage",
            generate("ACTOR", t.actor, Some("portrait"), "a knight"),
        )
        .await
        .unwrap_err();
        assert!(e.contains("not granted `images:generate`"), "{e}");
        assert_eq!(jobs_of(&t.state, t.gm).await, 0);
    });

    // The flag off: refused through the assistant too.
    let mut off = on();
    off[0].1 = Some("false");
    with(&off, || async {
        let t = table();
        let (_, _key) = connected_key(&t.state, t.gm).await;
        let grant = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            connect(
                &mut conn,
                t.gm,
                t.world,
                SCOPES,
                Perspective::GameMaster,
                None,
            )
            .await
        };
        let e = tool(
            &t.state,
            &grant,
            "generateImage",
            generate("ACTOR", t.actor, Some("portrait"), "a knight"),
        )
        .await
        .unwrap_err();
        assert!(e.contains("switched off"), "{e}");
        assert_eq!(jobs_of(&t.state, t.gm).await, 0);
    });
}

#[test]
fn a_character_connection_makes_pictures_for_its_character_only() {
    with(&on(), || async {
        let t = table();
        let mut db = test_db();
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, t.world, player, "Player");
        let scene = insert_test_scene_named(&mut db, t.world, t.gm, "Spec 112 MCP scene");
        let mine = insert_test_actor(&mut db, t.world, scene, player);
        let entry = insert_test_lore_entry(&mut db, t.world, t.gm);
        let (_, _key) = connected_key(&t.state, player).await;
        let (_, _gm_key) = connected_key(&t.state, t.gm).await;
        sqlx::query!(
            "UPDATE world_actors SET actor_type = 'character', is_npc = false
             WHERE id = ANY($1)",
            &[mine, t.actor][..]
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        // The world lets players and the GM's characters write, so what
        // refuses below is the picture's own rule.
        crate::graphql::assistants::set_capabilities(
            &mut crate::db::acquire(&t.state.pg).await.unwrap(),
            t.world,
            t.gm,
            crate::mcp::grant::WorldCapabilities::from_flags(true, true, true, true),
            chrono::Utc::now(),
        )
        .await
        .unwrap();

        // A player's connection: not the lore they cannot edit, not
        // another's character.
        let grant = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            connect(
                &mut conn,
                player,
                t.world,
                SCOPES,
                Perspective::Character,
                Some(mine),
            )
            .await
        };
        for refused in [
            generate("LORE_ENTRY", entry, Some("cover"), "a bell"),
            generate("ACTOR", t.actor, Some("portrait"), "not mine"),
        ] {
            let e = tool(&t.state, &grant, "generateImage", refused)
                .await
                .unwrap_err();
            assert!(!e.contains("not allowed assistants"), "{e}");
        }
        assert_eq!(jobs_of(&t.state, player).await, 0);

        // A Game Master's character connection: its character only, and the
        // answer is the written shape, carrying the job's id.
        let grant = {
            let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
            connect(
                &mut conn,
                t.gm,
                t.world,
                SCOPES,
                Perspective::Character,
                Some(t.actor),
            )
            .await
        };
        let e = tool(
            &t.state,
            &grant,
            "generateImage",
            generate("LORE_ENTRY", entry, Some("cover"), "a bell"),
        )
        .await
        .unwrap_err();
        assert!(e.contains("character"), "{e}");
        let asked = tool(
            &t.state,
            &grant,
            "generateImage",
            generate("ACTOR", t.actor, Some("portrait"), "my knight"),
        )
        .await
        .unwrap();
        assert_eq!(asked["written"], true, "{asked}");
        let job_id: Uuid = serde_json::from_value(asked["id"].clone()).unwrap();
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        let job = jobs::load(&mut conn, job_id).await.unwrap().unwrap();
        assert_eq!((job.requested_by, job.target_id), (Some(t.gm), t.actor));
    });
}

#[test]
fn a_worker_key_opens_no_assistant_connection() {
    with(&on(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
        // /mcp: the bearer layer finds no grant for it.
        let grant =
            crate::mcp::oauth::tokens::grant_for_access_token(&mut conn, &key, chrono::Utc::now())
                .await
                .unwrap();
        assert!(grant.is_none());
        // /api/graphql reads only the session cookie, never an
        // Authorization header, so a key there is nobody.
    });
}

// ── Spec 125 T021: sharing through assistants ──────────────────────────

#[test]
fn an_askers_assistant_finds_a_shared_generator_and_asks_it() {
    with(&crate::sharing::tests::sharing_on(), || async {
        let c = crate::sharing::tests::cast().await;
        let share = crate::sharing::tests::shared(&c).await;
        // B's character is a player's character, in a world that lets
        // players' assistants write.
        sqlx::query!(
            "UPDATE world_actors SET actor_type = 'character', is_npc = false WHERE id = $1",
            c.t.actor
        )
        .execute(&c.t.state.pg)
        .await
        .unwrap();
        crate::graphql::assistants::set_capabilities(
            &mut crate::db::acquire(&c.t.state.pg).await.unwrap(),
            c.t.world,
            c.t.gm,
            crate::mcp::grant::WorldCapabilities::from_flags(true, true, true, true),
            chrono::Utc::now(),
        )
        .await
        .unwrap();
        let grant = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.b,
                c.t.world,
                SCOPES,
                Perspective::Character,
                Some(c.t.actor),
            )
            .await
        };
        let seen = tool(
            &c.t.state,
            &grant,
            "worldConnectionShares",
            json!({ "worldId": c.t.world }),
        )
        .await
        .unwrap();
        let shares = &seen["worldConnectionShares"]["shares"];
        assert_eq!(shares[0]["id"], json!(share), "{seen}");
        assert_eq!(shares[0]["state"], json!("ONLINE"));
        let mut ask = generate("ACTOR", c.t.actor, Some("portrait"), "a knight");
        ask["input"]["shareId"] = json!(share);
        let asked = tool(&c.t.state, &grant, "generateImage", ask)
            .await
            .unwrap();
        assert_eq!(asked["generateImage"]["state"], "WAITING", "{asked}");
        let job: Uuid = serde_json::from_value(asked["generateImage"]["id"].clone()).unwrap();
        assert_eq!(
            crate::sharing::tests::claim_with(&c.t.state, &c.ka_secret).await,
            Some(job)
        );
    });
}

#[test]
fn sharing_through_an_assistant_needs_the_share_scope() {
    with(&crate::sharing::tests::sharing_on(), || async {
        let c = crate::sharing::tests::cast().await;
        let surface = McpSurface::from_sdl(&schema(&c.t.state).sdl()).unwrap();
        for name in ["shareConnection", "myConnectionShares"] {
            assert_eq!(
                surface.tool(name).expect("a tool").scope,
                "images:share",
                "{name}"
            );
        }
        assert_eq!(
            surface.tool("worldConnectionShares").expect("a tool").scope,
            "images:generate"
        );
        let args = json!({ "input": { "kind": "LOCAL_AI", "connectionId": c.ka,
            "worldId": c.t.world, "rules": { "runMode": "AT_ONCE", "dailyCap": null,
            "targets": "OWN_CHARACTERS", "sharerFirst": true } } });
        let without = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.t.gm,
                c.t.world,
                SCOPES,
                Perspective::GameMaster,
                None,
            )
            .await
        };
        assert!(!without.scopes.contains("images:share"));
        assert!(
            tool(&c.t.state, &without, "shareConnection", args.clone())
                .await
                .is_err()
        );
        let with_scope = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.t.gm,
                c.t.world,
                "world:read images:generate images:share",
                Perspective::GameMaster,
                None,
            )
            .await
        };
        let shared = tool(&c.t.state, &with_scope, "shareConnection", args)
            .await
            .unwrap();
        assert_eq!(
            shared["shareConnection"]["kind"],
            json!("LOCAL_AI"),
            "{shared}"
        );
    });
}

// ── Spec 125 T037: approving through assistants ────────────────────────

#[test]
fn the_sharers_assistant_lists_and_approves_and_no_one_elses_can() {
    with(&crate::sharing::tests::sharing_on(), || async {
        use crate::sharing::tests as s;
        let c = s::cast().await;
        let share = s::shared_with(&c, "WAITS_FOR_APPROVAL", None, "OWN_CHARACTERS", true).await;
        let job = s::ask(&c, share, "a knight of the north").await;
        let request = s::request_of(&c.t.state, job).await;
        // D: another member of W, with an assistant granted W and the scope.
        let (d, d_actor) = s::member_with_character(&c, "Spec 125 T037").await;
        let theirs = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                d,
                c.t.world,
                "world:read images:share",
                Perspective::Character,
                Some(d_actor),
            )
            .await
        };
        let random = Uuid::now_v7();
        let probe = tool(
            &c.t.state,
            &theirs,
            "approveSharedRequest",
            json!({ "sharedRequestId": request }),
        )
        .await
        .unwrap_err();
        let nothing = tool(
            &c.t.state,
            &theirs,
            "approveSharedRequest",
            json!({ "sharedRequestId": random }),
        )
        .await
        .unwrap_err();
        assert_eq!(
            probe.replace(&request.to_string(), "<id>"),
            nothing.replace(&random.to_string(), "<id>")
        );
        let listed = tool(&c.t.state, &theirs, "pendingSharedRequests", json!({}))
            .await
            .unwrap();
        assert_eq!(listed["pendingSharedRequests"], json!([]));

        let mine = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            connect(
                &mut conn,
                c.sharer,
                c.t.world,
                "world:read images:share",
                Perspective::GameMaster,
                None,
            )
            .await
        };
        let listed = tool(&c.t.state, &mine, "pendingSharedRequests", json!({}))
            .await
            .unwrap();
        let pending = &listed["pendingSharedRequests"];
        assert_eq!(pending[0]["id"], json!(request), "{listed}");
        assert_eq!(pending[0]["prompt"], json!("a knight of the north"));
        let approved = tool(
            &c.t.state,
            &mine,
            "approveSharedRequest",
            json!({ "sharedRequestId": request }),
        )
        .await
        .unwrap();
        assert_eq!(
            approved["approveSharedRequest"]["approval"],
            json!("APPROVED")
        );
    });
}

// ── Spec 107 T021 for spec 125: the lists keep to the grant ────────────

/// The sharer's own lists name no world, so reach checks nothing: an
/// assistant granted another of their worlds must still not read W's share,
/// its asker or the asker's description.
#[test]
fn the_sharers_lists_keep_to_the_worlds_the_assistant_was_granted() {
    with(&crate::sharing::tests::sharing_on(), || async {
        use crate::sharing::tests as s;
        let c = s::cast().await;
        let share = s::shared_with(&c, "WAITS_FOR_APPROVAL", None, "OWN_CHARACTERS", true).await;
        let job = s::ask(&c, share, "a knight of the north").await;
        let request = s::request_of(&c.t.state, job).await;
        let elsewhere = {
            let mut db = crate::test_support::pg::test_db();
            let world = crate::test_support::pg::insert_test_world(&mut db, c.sharer);
            insert_test_world_member(&mut db, world, c.sharer, "Owner");
            world
        };
        let lists = "world:read images:share";
        let (granted_elsewhere, granted_w) = {
            let mut conn = crate::db::acquire(&c.t.state.pg).await.unwrap();
            let gm = Perspective::GameMaster;
            (
                connect(&mut conn, c.sharer, elsewhere, lists, gm, None).await,
                connect(&mut conn, c.sharer, c.t.world, lists, gm, None).await,
            )
        };
        for (name, id) in [
            ("pendingSharedRequests", request),
            ("myConnectionShares", share),
        ] {
            let seen = tool(&c.t.state, &granted_elsewhere, name, json!({}))
                .await
                .unwrap();
            assert_eq!(seen[name], json!([]), "{name}: {seen}");
            let seen = tool(&c.t.state, &granted_w, name, json!({})).await.unwrap();
            let listed = seen[name].as_array().expect("a list");
            assert_eq!(listed.len(), 1, "{name}: {seen}");
            assert_eq!(listed[0]["id"], json!(id), "{name}: {seen}");
        }
    });
}
