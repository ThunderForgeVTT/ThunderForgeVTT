//! Spec 129 US2: a location's views are added, reworded, put in order,
//! drawn and removed by whoever may edit its entry, and the first with a
//! picture is offered for the location's next one. A child of `tests`, for
//! its helpers.

use super::*;
use crate::graphql::mutations_lore::{CreateLoreEntryInput, create_lore_entry_impl};
use crate::picture_references::ask::Drawing;
use crate::picture_references::uses::Kind;
use crate::sharing::tests::{data, gql, make};
use crate::test_support::pg::insert_test_world_member;

fn on_with_references() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = on();
    vars.push(("THUNDERFORGE_FEATURE_PICTURE_REFERENCES", Some("true")));
    vars
}

async fn set_kind(t: &Table, entry: Uuid, kind: Option<&str>) {
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = $2 WHERE id = $1",
        entry,
        kind
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
}

/// A location in the table's world.
async fn place(t: &Table) -> Uuid {
    let input = CreateLoreEntryInput {
        world_id: t.world,
        title: "The Gilded Tankard".into(),
        content: None,
        hidden: None,
    };
    let entry = create_lore_entry_impl(&t.state, t.gm, false, input)
        .await
        .unwrap()
        .id;
    set_kind(t, entry, Some("location")).await;
    entry
}

async fn add(t: &Table, user: Uuid, entry: Uuid, name: &str) -> async_graphql::Response {
    let doc = format!(
        r#"mutation {{ addPlaceView(entryId: "{entry}", name: "{name}", words: "Oak and iron") {{
             id name words picture {{ version }} }} }}"#
    );
    gql(&t.state, user, &doc).await
}

async fn added(t: &Table, entry: Uuid, name: &str) -> Uuid {
    let view = data(add(t, t.gm, entry, name).await)["addPlaceView"].clone();
    assert_eq!(view["picture"], Value::Null);
    view["id"].as_str().unwrap().parse().unwrap()
}

async fn list(t: &Table, user: Uuid, entry: Uuid) -> async_graphql::Response {
    let doc = format!(
        r#"{{ placeViews(entryId: "{entry}") {{ id name words picture {{ versionId version }} }} }}"#
    );
    gql(&t.state, user, &doc).await
}

async fn views(t: &Table, entry: Uuid) -> Value {
    data(list(t, t.gm, entry).await)["placeViews"].clone()
}

fn names(views: &Value) -> Vec<&str> {
    let views = views.as_array().unwrap();
    views.iter().map(|v| v["name"].as_str().unwrap()).collect()
}

async fn suggested(t: &Table, user: Uuid, entry: Uuid) -> Value {
    let doc = format!(
        r#"{{ imageGenerationStatus(worldId: "{}", target: {{ kind: LORE_ENTRY, id: "{entry}" }}) {{
             suggestedReferences {{ kind id name }} }} }}"#,
        t.world
    );
    data(gql(&t.state, user, &doc).await)["imageGenerationStatus"]["suggestedReferences"].clone()
}

fn view_request(view: Uuid, prompt: &str) -> Request {
    Request {
        target: Target {
            kind: TargetKind::PlaceView,
            id: view,
            role: None,
        },
        ..portrait(view, prompt)
    }
}

async fn draw(t: &Table, key: &str, view: Uuid, prompt: &str) {
    let job = admit(&t.state, &person(t.gm), view_request(view, prompt))
        .await
        .expect("asked");
    make(&t.state, key, job.id).await;
    accept::accept(&t.state, t.gm, false, None, job.id, false)
        .await
        .expect("approved");
}

#[test]
fn views_are_added_reworded_put_in_order_and_removed() {
    with(&on_with_references(), || async {
        let t = table();
        let entry = place(&t).await;
        assert_eq!(views(&t, entry).await, json!([]));
        let gate = added(&t, entry, "the gate").await;
        let hall = added(&t, entry, "the great hall").await;
        assert_eq!(
            names(&views(&t, entry).await),
            ["the gate", "the great hall"]
        );

        let reword = async |name: &str| {
            let doc = format!(
                r#"mutation {{ updatePlaceView(id: "{gate}", name: "{name}", words: " Rusted ") {{
                     name words }} }}"#
            );
            gql(&t.state, t.gm, &doc).await
        };
        assert_eq!(
            data(reword("the old gate").await)["updatePlaceView"],
            json!({ "name": "the old gate", "words": "Rusted" })
        );
        assert_eq!(refused(&reword("The Great Hall").await), "BAD_INPUT");
        assert_eq!(refused(&reword(" ").await), "BAD_INPUT");

        let order = async |ids: Value| {
            let doc = format!(
                r#"mutation {{ reorderPlaceViews(entryId: "{entry}", ids: {ids}) {{ name }} }}"#
            );
            gql(&t.state, t.gm, &doc).await
        };
        let moved = data(order(json!([hall, gate])).await);
        assert_eq!(
            names(&moved["reorderPlaceViews"]),
            ["the great hall", "the old gate"]
        );
        for wrong in [
            json!([hall]),
            json!([hall, hall]),
            json!([hall, gate, Uuid::now_v7()]),
        ] {
            assert_eq!(refused(&order(wrong).await), "BAD_INPUT");
        }

        let remove = format!(r#"mutation {{ removePlaceView(id: "{hall}") }}"#);
        assert_eq!(
            data(gql(&t.state, t.gm, &remove).await)["removePlaceView"],
            true
        );
        assert_eq!(names(&views(&t, entry).await), ["the old gate"]);
        added(&t, entry, "the cellar").await;
        assert_eq!(
            names(&views(&t, entry).await),
            ["the old gate", "the cellar"]
        );
    });
}

#[test]
fn two_people_adding_a_twelfth_view_get_one() {
    with(&on_with_references(), || async {
        let t = table();
        let entry = place(&t).await;
        for n in 0..11 {
            added(&t, entry, &format!("view {n}")).await;
        }
        // A server of its own each: one alone takes turns at its pool.
        let other = Table {
            state: test_app_state(),
            ..t
        };
        let here = Table {
            state: test_app_state(),
            ..other
        };
        let (a, b) = tokio::join!(
            add(&here, here.gm, entry, "one"),
            add(&other, other.gm, entry, "two")
        );
        let refusals: Vec<String> = [&a, &b]
            .into_iter()
            .filter(|r| !r.errors.is_empty())
            .map(refused)
            .collect();
        assert_eq!(refusals, ["TOO_MANY_VIEWS"]);
        assert_eq!(names(&views(&here, entry).await).len(), 12);
    });
}

#[test]
fn a_view_is_drawn_from_its_words_alone_and_offered_once_approved() {
    with(&on_with_references(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let entry = place(&t).await;
        let gate = added(&t, entry, "the gate").await;
        let hall = added(&t, entry, "the great hall").await;
        assert_eq!(suggested(&t, t.gm, entry).await, json!([]));

        draw(&t, &key, hall, "A long table under a round window").await;
        let now = views(&t, entry).await;
        assert_eq!(now[0]["picture"], Value::Null);
        assert_eq!(now[1]["picture"]["version"], 1);
        assert_eq!(now[1]["words"], "A long table under a round window");
        // The gate comes first, and has no picture to paint from yet.
        assert_eq!(suggested(&t, t.gm, entry).await[0]["id"], json!(hall));

        // Another view of the same place does not carry the hall (FR-014).
        let mut with_hall = view_request(gate, "Oak and iron");
        with_hall.drawing = Drawing {
            references: vec![(Kind::View, hall)],
            ..Drawing::default()
        };
        let e = admit(&t.state, &person(t.gm), with_hall)
            .await
            .expect_err("a view is drawn on its own");
        assert_eq!(code(&e), "BAD_INPUT");
        draw(&t, &key, gate, "Oak and iron").await;
        let carried = sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM image_generation_references r
               JOIN image_generation_jobs j ON j.id = r.job_id WHERE j.target_id = $1"#,
            gate
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(carried, 0);
        let offered = suggested(&t, t.gm, entry).await;
        assert_eq!(
            offered,
            json!([{ "kind": "VIEW", "id": gate, "name": "the gate" }])
        );
    });
}

#[test]
fn views_are_kept_but_neither_shown_nor_offered_while_it_is_no_location() {
    with(&on_with_references(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let entry = place(&t).await;
        let gate = added(&t, entry, "the gate").await;
        draw(&t, &key, gate, "Oak and iron").await;

        set_kind(&t, entry, Some("faction")).await;
        assert_eq!(refused(&list(&t, t.gm, entry).await), "NOT_A_PLACE");
        assert_eq!(
            refused(&add(&t, t.gm, entry, "another").await),
            "NOT_A_PLACE"
        );
        assert_eq!(suggested(&t, t.gm, entry).await, json!([]));
        let e = admit(&t.state, &person(t.gm), view_request(gate, "Oak"))
            .await
            .expect_err("no longer a place");
        assert_eq!(code(&e), "NOT_A_PLACE");

        set_kind(&t, entry, Some("location")).await;
        assert_eq!(views(&t, entry).await[0]["picture"]["version"], 1);
    });
}

#[test]
fn views_are_for_whoever_may_edit_the_entry_and_nobody_learns_of_them() {
    with(&on_with_references(), || async {
        let t = table();
        let (_, key) = connected_key(&t.state, t.gm).await;
        let entry = place(&t).await;
        let gate = added(&t, entry, "the gate").await;
        draw(&t, &key, gate, "Oak and iron").await;
        let player = {
            let mut db = test_db();
            let user = insert_test_user(&mut db);
            insert_test_world_member(&mut db, t.world, user, "Player");
            user
        };
        assert_eq!(refused(&add(&t, player, entry, "mine").await), "FORBIDDEN");
        let there = list(&t, player, entry).await;
        let absent = list(&t, player, Uuid::now_v7()).await;
        assert_eq!(refused(&there), "FORBIDDEN");
        assert_eq!(there.errors[0].message, absent.errors[0].message);
        for doc in [
            format!(r#"mutation {{ removePlaceView(id: "{gate}") }}"#),
            format!(
                r#"mutation {{ updatePlaceView(id: "{gate}", name: "a", words: "b") {{ id }} }}"#
            ),
            format!(
                r#"mutation {{ reorderPlaceViews(entryId: "{entry}", ids: ["{gate}"]) {{ id }} }}"#
            ),
        ] {
            assert_eq!(refused(&gql(&t.state, player, &doc).await), "FORBIDDEN");
        }
        assert_eq!(names(&views(&t, entry).await), ["the gate"]);
    });
}

#[test]
fn a_paused_world_changes_no_view() {
    with(&on_with_references(), || async {
        let t = table();
        let entry = place(&t).await;
        let gate = added(&t, entry, "the gate").await;
        sqlx::query!(
            "INSERT INTO world_play_pauses
               (id, world_id, world_name, paused_by, paused_by_name, grounds, created_by,
                updated_by)
             VALUES ($1, $2, 'A World', $3, 'operator', 'Spec 129 test pause', $3, $3)",
            Uuid::now_v7(),
            t.world,
            t.gm
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(
            refused(&add(&t, t.gm, entry, "another").await),
            "WORLD_PLAY_PAUSED"
        );
        let remove = format!(r#"mutation {{ removePlaceView(id: "{gate}") }}"#);
        assert_eq!(
            refused(&gql(&t.state, t.gm, &remove).await),
            "WORLD_PLAY_PAUSED"
        );
        assert_eq!(names(&views(&t, entry).await), ["the gate"]);
    });
}

#[test]
fn views_are_behind_the_switch() {
    with(&on(), || async {
        let t = table();
        let entry = place(&t).await;
        assert_eq!(refused(&list(&t, t.gm, entry).await), "FEATURE_OFF");
        assert_eq!(refused(&add(&t, t.gm, entry, "x").await), "FEATURE_OFF");
    });
}
