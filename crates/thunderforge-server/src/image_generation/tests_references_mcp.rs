//! Spec 129 US4: an assistant draws, looks at, approves and paints from a
//! sheet as its person would, reaches no more than they do, and a view or
//! picture it may not reach reads like one that is not there. A child of
//! `tests`, for its helpers.

use super::mcp::{connect, make_it, schema, tool};
use super::references::{editor, hello, on_with_references, sheet};
use super::*;
use crate::mcp::grant::{McpGrant, Perspective, WorldCapabilities};
use crate::mcp::tools::McpSurface;
use crate::picture_references::PLACE_KIND;
use crate::test_support::pg::{
    insert_test_actor, insert_test_lore_entry, insert_test_scene_named, insert_test_user,
    insert_test_world_member, test_db,
};

const ALL: &str = "world:read images:generate content:delete";

async fn assistant(
    t: &Table,
    user: Uuid,
    scopes: &str,
    perspective: Perspective,
    actor: Option<Uuid>,
) -> McpGrant {
    let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
    connect(&mut conn, user, t.world, scopes, perspective, actor).await
}

/// The world lets every assistant write.
async fn assistants_may_write(t: &Table) {
    let mut conn = crate::db::acquire(&t.state.pg).await.unwrap();
    crate::graphql::assistants::set_capabilities(
        &mut conn,
        t.world,
        t.gm,
        WorldCapabilities::from_flags(true, true, true, true),
        chrono::Utc::now(),
    )
    .await
    .unwrap();
}

async fn gm_assistant(t: &Table) -> McpGrant {
    assistants_may_write(t).await;
    assistant(t, t.gm, ALL, Perspective::GameMaster, None).await
}

async fn location(t: &Table) -> Uuid {
    let entry = insert_test_lore_entry(&mut test_db(), t.world, t.gm);
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = $2 WHERE id = $1",
        entry,
        PLACE_KIND
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    entry
}

async fn version_of(t: &Table) -> Uuid {
    sqlx::query_scalar!(
        "SELECT current_version_id AS \"id!\" FROM actor_reference_sheets WHERE actor_id = $1",
        t.actor
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap()
}

#[test]
fn each_tool_asks_for_its_scope() {
    with(&on_with_references(), || async {
        let t = table();
        let surface = McpSurface::from_sdl(&schema(&t.state).sdl()).unwrap();
        for (name, scope) in [
            ("actorReferenceSheet", "images:generate"),
            ("updateActorReferenceSheet", "images:generate"),
            ("removeActorReferenceSheet", "content:delete"),
            ("requestActorSheetUpload", "characters:write"),
            ("placeViews", "images:generate"),
            ("addPlaceView", "images:generate"),
            ("updatePlaceView", "images:generate"),
            ("reorderPlaceViews", "images:generate"),
            ("removePlaceView", "content:delete"),
            ("requestPlaceViewUpload", "lore:write"),
            ("pictureReferenceLink", "images:generate"),
        ] {
            assert_eq!(surface.tool(name).expect(name).scope, scope, "{name}");
        }
        // Called without its scope, a tool refuses (the mount does not even
        // list it).
        sheet(&t.state, t.actor, t.gm).await;
        let reader = assistant(&t, t.gm, "world:read", Perspective::GameMaster, None).await;
        let maker = assistant(
            &t,
            t.gm,
            "world:read images:generate",
            Perspective::GameMaster,
            None,
        )
        .await;
        let of_actor = json!({ "actorId": t.actor });
        for (grant, name) in [
            (&reader, "actorReferenceSheet"),
            (&maker, "removeActorReferenceSheet"),
        ] {
            assert!(
                tool(&t.state, grant, name, of_actor.clone()).await.is_err(),
                "{name}"
            );
        }
    });
}

#[test]
fn an_assistant_draws_a_sheet_and_paints_a_portrait_from_it() {
    with(&on_with_references(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        hello(&t.state, &key, Some("supported")).await;
        let grant = gm_assistant(&t).await;
        let ask = async |target: Value, rest: Value| -> Uuid {
            let mut input = json!({ "target": target, "prompt": "Grey cloak" });
            input
                .as_object_mut()
                .unwrap()
                .extend(rest.as_object().unwrap().clone());
            let made = tool(&t.state, &grant, "generateImage", json!({ "input": input }))
                .await
                .unwrap();
            make_it(&t.state, &key).await;
            serde_json::from_value(made["generateImage"]["id"].clone()).unwrap()
        };
        let of_actor = json!({ "actorId": t.actor });

        let job = ask(
            json!({ "kind": "ACTOR_SHEET", "id": t.actor }),
            json!({ "subject": "a tall woman", "depictedAs": "WOMAN" }),
        )
        .await;
        let before = tool(&t.state, &grant, "actorReferenceSheet", of_actor.clone())
            .await
            .unwrap();
        assert_eq!(before["actorReferenceSheet"]["picture"], Value::Null);
        tool(
            &t.state,
            &grant,
            "acceptGeneratedImage",
            json!({ "jobId": job }),
        )
        .await
        .unwrap();
        let after = tool(&t.state, &grant, "actorReferenceSheet", of_actor.clone())
            .await
            .unwrap();
        let version = after["actorReferenceSheet"]["picture"]["versionId"].clone();
        assert_eq!(version, json!(version_of(&t).await));
        let link = tool(
            &t.state,
            &grant,
            "pictureReferenceLink",
            json!({ "versionId": version }),
        )
        .await
        .unwrap();
        assert!(
            link["pictureReferenceLink"]["url"]
                .as_str()
                .unwrap()
                .starts_with("https://vtt.example/api/picture-reference-links/")
        );

        let portrait = ask(
            json!({ "kind": "ACTOR", "id": t.actor, "role": "portrait" }),
            json!({ "references": [{ "kind": "SHEET", "id": t.actor }] }),
        )
        .await;
        let read = tool(
            &t.state,
            &grant,
            "imageGenerationJob",
            json!({ "id": portrait }),
        )
        .await
        .unwrap();
        assert_eq!(
            read["imageGenerationJob"]["references"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        tool(&t.state, &grant, "removeActorReferenceSheet", of_actor)
            .await
            .unwrap();
    });
}

#[test]
fn a_connection_as_one_character_reaches_its_sheet_and_no_view() {
    with(&on_with_references(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let other = {
            let mut db = test_db();
            let scene = insert_test_scene_named(&mut db, t.world, t.gm, "Elsewhere");
            insert_test_actor(&mut db, t.world, scene, t.gm)
        };
        sheet(&t.state, other, t.gm).await;
        let place = location(&t).await;
        assistants_may_write(&t).await;
        // Its player's, who holds this character and no other.
        let player = editor(&t).await;
        let grant = assistant(
            &t,
            player,
            "world:read images:generate",
            Perspective::Character,
            Some(t.actor),
        )
        .await;
        let own = tool(
            &t.state,
            &grant,
            "actorReferenceSheet",
            json!({ "actorId": t.actor }),
        )
        .await
        .unwrap();
        assert_ne!(own["actorReferenceSheet"]["picture"], Value::Null);
        for (name, args) in [
            ("actorReferenceSheet", json!({ "actorId": other })),
            ("placeViews", json!({ "entryId": place })),
            (
                "addPlaceView",
                json!({ "entryId": place, "name": "Yard", "words": "a yard" }),
            ),
        ] {
            assert!(tool(&t.state, &grant, name, args).await.is_err(), "{name}");
        }
    });
}

#[test]
fn what_an_assistant_may_not_reach_reads_as_absent() {
    with(&on_with_references(), || async {
        let t = table();
        sheet(&t.state, t.actor, t.gm).await;
        let version = version_of(&t).await;
        let gm = gm_assistant(&t).await;
        let place = location(&t).await;
        tool(
            &t.state,
            &gm,
            "addPlaceView",
            json!({ "entryId": place, "name": "Yard", "words": "a yard" }),
        )
        .await
        .unwrap();
        let view = sqlx::query_scalar!(
            "SELECT id FROM lore_place_views WHERE lore_entry_id = $1",
            place
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        let player = {
            let mut db = test_db();
            let user = insert_test_user(&mut db);
            insert_test_world_member(&mut db, t.world, user, "Player");
            user
        };
        let grant = assistant(&t, player, ALL, Perspective::Character, Some(t.actor)).await;
        for (name, arg, there, more) in [
            ("pictureReferenceLink", "versionId", version, json!({})),
            (
                "updatePlaceView",
                "id",
                view,
                json!({ "name": "Gate", "words": "a gate" }),
            ),
            ("removePlaceView", "id", view, json!({})),
        ] {
            let mut words = Vec::new();
            for id in [there, Uuid::now_v7()] {
                let mut args = more.clone();
                args[arg] = json!(id);
                let said = tool(&t.state, &grant, name, args).await.unwrap_err();
                words.push(said.replace(&id.to_string(), "<id>"));
            }
            assert_eq!(words[0], words[1], "{name}");
        }
        // As what to draw, too.
        let mut words = Vec::new();
        for id in [view, Uuid::now_v7()] {
            let args = json!({ "input": {
                "target": { "kind": "PLACE_VIEW", "id": id }, "prompt": "a yard" } });
            let said = tool(&t.state, &grant, "generateImage", args)
                .await
                .unwrap_err();
            words.push(said.replace(&id.to_string(), "<id>"));
        }
        assert_eq!(words[0], words[1], "generateImage");
    });
}
