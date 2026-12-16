//! Walking between floors, against a real database: stairs that take a
//! token, stairs that refuse, stairs that ask first, and the two things a
//! pair of stairs must never do — bounce a token back, or leave its torch
//! behind.

use super::*;
use crate::graphql::mutations_interactives::{activate_interactive_as, decide_request_impl};
use crate::scene_levels::tests::{Table, seat_a_table};
use crate::test_support::db_sync;

const STEP: f64 = 100.0;

/// A square region, `STEP` on a side, with its corner at `at`.
fn region(t: &Table, level: Uuid, at: (f64, f64), activation: &str) -> Uuid {
    place(
        t,
        level,
        "region",
        None,
        Some(serde_json::json!({
            "shape": "rect", "x": at.0, "y": at.1, "width": STEP, "height": STEP,
        })),
        "enter",
        activation,
    )
}

fn place(
    t: &Table,
    level: Uuid,
    kind: &str,
    subject: Option<Uuid>,
    geometry: Option<serde_json::Value>,
    trigger: &str,
    activation: &str,
) -> Uuid {
    let (scene_id, gm) = (t.scene_id, t.gm);
    let (kind, trigger, activation) = (
        kind.to_string(),
        trigger.to_string(),
        activation.to_string(),
    );
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "INSERT INTO interactives
                     (scene_id, level_id, subject_kind, subject_ref, geometry, trigger,
                      activation, fire_mode, created_by, updated_by)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, 'repeatable', $8, $8)
                 RETURNING interactive_id",
                scene_id,
                level,
                kind,
                subject,
                geometry,
                trigger,
                activation,
                gm,
            )
            .fetch_one(c)
            .await
        })
    })
    .expect("an interactive is placed")
}

/// Point `from` at `to` as its way between levels.
fn lead(_t: &Table, from: Uuid, to: Uuid) {
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE interactives SET effect_id = $2, effect_config = $3
                 WHERE interactive_id = $1",
                from,
                TRAVEL,
                serde_json::json!({ "partner": to.to_string() }),
            )
            .execute(c)
            .await
        })
    })
    .unwrap();
}

/// Stairs: a region on each of two levels, each leading to the other.
fn stairs(t: &Table, below: Uuid, above: Uuid, activation: &str) -> (Uuid, Uuid) {
    let foot = region(t, below, (500.0, 500.0), activation);
    let head = region(t, above, (900.0, 100.0), activation);
    lead(t, foot, head);
    lead(t, head, foot);
    (foot, head)
}

/// `moveOwnToken`, through the schema, as the player would send it.
async fn walk(t: &Table, user: Uuid, token: Uuid, to: (f64, f64)) -> serde_json::Value {
    let response = t
        .ask(
            user,
            format!(
                "mutation {{ moveOwnToken(tokenId: \"{token}\", x: {}, y: {}) \
                 {{ tokenId levelId x y }} }}",
                to.0, to.1
            ),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap()["moveOwnToken"].clone()
}

fn where_is(_t: &Table, token: Uuid) -> (Uuid, f64, f64) {
    let row = db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "SELECT level_id, x, y FROM tokens WHERE token_id = $1 LIMIT 1",
                token
            )
            .fetch_one(c)
            .await
        })
    })
    .unwrap();
    (row.level_id, row.x, row.y)
}

fn events_of(t: &Table, code: i32) -> Vec<serde_json::Value> {
    let world_id = t.world_id;
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT token_event FROM world_events
                 WHERE world_id = $1 AND event_code = $2 ORDER BY id ASC",
                world_id,
                code,
            )
            .fetch_all(c)
            .await
        })
    })
    .unwrap()
    .into_iter()
    .flatten()
    .collect()
}

#[test]
fn arrivals_fan_out_instead_of_stacking() {
    let centre = (50.0, 50.0);
    assert_eq!(free_spot(centre, 10.0, &[]), centre);
    let second = free_spot(centre, 10.0, &[centre]);
    assert_ne!(second, centre);
    let third = free_spot(centre, 10.0, &[centre, second]);
    assert!(third != centre && third != second);
    // Deterministic: the same crowd fans out the same way.
    assert_eq!(free_spot(centre, 10.0, &[centre]), second);
}

#[tokio::test]
async fn walking_onto_the_stairs_takes_the_token_and_its_torch_and_does_not_bounce() {
    let t = seat_a_table();
    let loft = t.level("Loft");
    stairs(&t, t.ground, loft, "anyone");
    let ann = t.token(t.ann, None, (100.0, 100.0));
    let torch = sqlx::query_scalar!(
        "INSERT INTO light_sources
             (scene_id, x, y, radius, bright_radius, intensity, attached_token_id,
              created_by, updated_by)
         VALUES ($1, 100.0, 100.0, 40.0, 20.0, 1.0, $2, $3, $3)
         RETURNING light_id",
        t.scene_id,
        ann,
        t.gm,
    )
    .fetch_one(&mut *t.conn().await)
    .await
    .unwrap();

    // A step that does not reach the stairs is only a step.
    let stepped = walk(&t, t.ann, ann, (300.0, 300.0)).await;
    assert_eq!(stepped["levelId"], t.ground.to_string());

    // Onto the foot of the stairs: the answer is already the loft, at the
    // middle of the head of the stairs.
    let arrived = walk(&t, t.ann, ann, (550.0, 550.0)).await;
    assert_eq!(arrived["levelId"], loft.to_string());
    assert_eq!(
        (arrived["x"].as_f64(), arrived["y"].as_f64()),
        (Some(950.0), Some(150.0))
    );
    assert_eq!(where_is(&t, ann), (loft, 950.0, 150.0));

    // The torch is where she is.
    let lit = sqlx::query!(
        "SELECT level_id, x, y FROM light_sources WHERE light_id = $1 LIMIT 1",
        torch
    )
    .fetch_one(&mut *t.conn().await)
    .await
    .map(|row| (row.level_id, row.x, row.y))
    .unwrap();
    assert_eq!(lit, (loft, 950.0, 150.0));

    // She arrived *inside* the head of the stairs, and was not sent back:
    // arriving is not entering, and neither is a step taken within it.
    let shuffled = walk(&t, t.ann, ann, (960.0, 160.0)).await;
    assert_eq!(shuffled["levelId"], loft.to_string());
    assert_eq!(where_is(&t, ann), (loft, 960.0, 160.0));

    // Out and back in is a deliberate trip down.
    walk(&t, t.ann, ann, (700.0, 150.0)).await;
    let down = walk(&t, t.ann, ann, (950.0, 150.0)).await;
    assert_eq!(down["levelId"], t.ground.to_string());
    assert_eq!(where_is(&t, ann), (t.ground, 550.0, 550.0));

    // Two trips, two travel events, and neither says which floor.
    let travelled = events_of(&t, crate::world_events::EVENT_CODE_TOKEN_TRAVELLED);
    assert_eq!(travelled.len(), 2);
    assert_eq!(
        travelled[0],
        serde_json::json!({ "token_id": ann, "scene_id": t.scene_id })
    );

    // Ben, who stayed downstairs, saw none of the loft while she was there —
    // and now that she is back, he sees her again.
    let ben = t.token(t.ben, None, (0.0, 0.0));
    let seen = t.tokens_seen(t.ben, None).await;
    assert!(seen.contains(&ann.to_string()) && seen.contains(&ben.to_string()));
}

#[tokio::test]
async fn game_master_only_stairs_let_a_player_walk_over_them() {
    let t = seat_a_table();
    let loft = t.level("Loft");
    stairs(&t, t.ground, loft, "gm_only");
    let ann = t.token(t.ann, None, (100.0, 100.0));

    let stood = walk(&t, t.ann, ann, (550.0, 550.0)).await;
    assert_eq!(stood["levelId"], t.ground.to_string());
    assert_eq!(
        where_is(&t, ann),
        (t.ground, 550.0, 550.0),
        "the move itself stands"
    );
    assert!(events_of(&t, crate::world_events::EVENT_CODE_TOKEN_TRAVELLED).is_empty());
}

#[tokio::test]
async fn stairs_that_need_approval_ask_and_take_the_token_when_approved() {
    let t = seat_a_table();
    let loft = t.level("Loft");
    stairs(&t, t.ground, loft, "requires_approval");
    let ann = t.token(t.ann, None, (100.0, 100.0));

    // She walks on and stays; a request is waiting, and it knows who asked.
    let stood = walk(&t, t.ann, ann, (550.0, 550.0)).await;
    assert_eq!(stood["levelId"], t.ground.to_string());
    let (request_id, traveller): (Uuid, Option<Uuid>) = sqlx::query!(
        "SELECT request_id, token_id FROM interaction_requests WHERE scene_id = $1 LIMIT 1",
        t.scene_id
    )
    .fetch_one(&mut *t.conn().await)
    .await
    .map(|row| (row.request_id, row.token_id))
    .expect("a request was raised");
    assert_eq!(traveller, Some(ann));

    let decided = decide_request_impl(&t.state, t.gm, false, request_id, true)
        .await
        .expect("the Game Master approves");
    assert_eq!(decided.outcome, "performed");
    assert_eq!(where_is(&t, ann), (loft, 950.0, 150.0));
}

#[tokio::test]
async fn a_locked_door_refuses_and_an_open_one_is_clicked_through_by_a_named_token() {
    let t = seat_a_table();
    let cellar = t.level("Cellar");
    let ann = t.token(t.ann, None, (100.0, 100.0));

    // A trapdoor on the ground floor, leading to a region in the cellar.
    let trapdoor = sqlx::query_scalar!(
        "INSERT INTO walls
             (scene_id, x1, y1, x2, y2, door_state, locked, created_by, updated_by)
         VALUES ($1, 200.0, 200.0, 300.0, 200.0, 'closed', true, $2, $2)
         RETURNING wall_id",
        t.scene_id,
        t.gm,
    )
    .fetch_one(&mut *t.conn().await)
    .await
    .unwrap();
    let hatch = place(
        &t,
        t.ground,
        "door",
        Some(trapdoor),
        None,
        "click",
        "anyone",
    );
    let landing = region(&t, cellar, (0.0, 0.0), "anyone");
    lead(&t, hatch, landing);

    let locked = activate_interactive_as(&t.state, t.ann, false, hatch, Some(ann))
        .await
        .expect("a locked door is an answer, not an error");
    assert_eq!(
        (locked.outcome.as_str(), locked.reason.as_deref()),
        ("refused", Some("locked"))
    );
    assert_eq!(where_is(&t, ann).0, t.ground);

    sqlx::query!(
        "UPDATE walls SET locked = false WHERE wall_id = $1",
        trapdoor
    )
    .execute(&mut *t.conn().await)
    .await
    .unwrap();

    // A click has to say who is going, and it has to be the caller's token.
    assert!(
        activate_interactive_as(&t.state, t.ann, false, hatch, None)
            .await
            .is_err(),
        "nobody named"
    );
    let bens = t.token(t.ben, None, (0.0, 0.0));
    assert!(
        activate_interactive_as(&t.state, t.ann, false, hatch, Some(bens))
            .await
            .is_err(),
        "somebody else's token"
    );
    assert_eq!(where_is(&t, bens).0, t.ground);

    let through = activate_interactive_as(&t.state, t.ann, false, hatch, Some(ann))
        .await
        .expect("down the hatch");
    assert_eq!(through.outcome, "performed");
    assert_eq!(where_is(&t, ann), (cellar, 50.0, 50.0));

    // From the cellar she cannot use the hatch on the floor above.
    assert!(
        activate_interactive_as(&t.state, t.ann, false, hatch, Some(ann))
            .await
            .is_err(),
        "a ladder is not climbed from another floor"
    );
}

#[tokio::test]
async fn a_way_that_leads_nowhere_takes_nobody() {
    let t = seat_a_table();
    let loft = t.level("Loft");
    let ann = t.token(t.ann, None, (100.0, 100.0));

    // Its partner is in another scene.
    let other = crate::test_support::pg::insert_test_scene_named(
        &mut crate::test_support::pg::test_db(),
        t.world_id,
        t.gm,
        "Elsewhere",
    );
    let foot = region(&t, t.ground, (500.0, 500.0), "anyone");
    let abroad = sqlx::query_scalar!(
        "INSERT INTO interactives
             (scene_id, subject_kind, geometry, trigger, activation, fire_mode,
              created_by, updated_by)
         VALUES ($1, 'region', $2, 'enter', 'anyone', 'repeatable', $3, $3)
         RETURNING interactive_id",
        other,
        serde_json::json!({
            "shape": "rect", "x": 0.0, "y": 0.0, "width": STEP, "height": STEP,
        }),
        t.gm,
    )
    .fetch_one(&mut *t.conn().await)
    .await
    .unwrap();
    lead(&t, foot, abroad);

    let stood = walk(&t, t.ann, ann, (550.0, 550.0)).await;
    assert_eq!(stood["levelId"], t.ground.to_string());
    assert_eq!(where_is(&t, ann), (t.ground, 550.0, 550.0));

    let mut conn = t.conn().await;
    let via = crate::interaction::load(&mut conn, foot).await.unwrap().row;
    assert_eq!(
        travel(&mut conn, ann, &via, t.gm).await.unwrap_err(),
        TravelError::NoDestination
    );

    // Its partner is gone entirely.
    lead(&t, foot, Uuid::now_v7());
    let via = crate::interaction::load(&mut conn, foot).await.unwrap().row;
    assert_eq!(
        travel(&mut conn, ann, &via, t.gm).await.unwrap_err(),
        TravelError::NoDestination
    );
    drop(conn);

    // A partner on the same level is allowed: that is a teleporter.
    let pad = region(&t, t.ground, (800.0, 800.0), "anyone");
    lead(&t, foot, pad);
    walk(&t, t.ann, ann, (100.0, 100.0)).await;
    let jumped = walk(&t, t.ann, ann, (550.0, 550.0)).await;
    assert_eq!(jumped["levelId"], t.ground.to_string());
    assert_eq!(where_is(&t, ann), (t.ground, 850.0, 850.0));
    let _ = loft;
}

#[tokio::test]
async fn a_game_masters_drag_never_travels() {
    let t = seat_a_table();
    let loft = t.level("Loft");
    stairs(&t, t.ground, loft, "anyone");
    let ann = t.token(t.ann, None, (100.0, 100.0));

    // `updateToken` is the Game Master arranging the board. Dropping a token
    // on the stairs puts it on the stairs.
    let response = t
        .ask(
            t.gm,
            format!(
                "mutation {{ updateToken(tokenId: \"{ann}\", input: {{ x: 550, y: 550 }}) \
                 {{ levelId }} }}"
            ),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert_eq!(where_is(&t, ann), (t.ground, 550.0, 550.0));
}
