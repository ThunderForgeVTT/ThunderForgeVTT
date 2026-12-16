//! Shape mutations: who may write which shape (spec 082), and the older
//! world-role and visibility tests moved here from `mutations_shapes.rs`.

use super::*;

/// The rule every shape mutation (`create_shape`/`update_shape`/`delete_shape`) now asks, in the one place they all ask
/// it: authority to author content on a scene is the caller's **world
/// role** — Owner or GM — not who happened to create the scene.
///
/// This replaces `shape_mutations_are_scoped_to_scene_owner`, which asserted the old rule faithfully.
/// That rule was the bug: two people both holding GM authority in one
/// world, writing to one scene, had exactly half the writes refused,
/// because whichever of them had not created the scene was refused every
/// time. Both directions of that break are asserted below, along with the
/// two answers that must stay refusals — a GM's new authority must not
/// leak down to Players or out to non-members.
#[tokio::test]
async fn shape_authority_follows_the_world_role_not_the_scene_creator() {
    use crate::test_support::pg::{
        insert_test_scene_named, insert_test_user, insert_test_world, insert_test_world_member,
        test_db,
    };
    use crate::world::twins::is_dm_of_scene;

    let state = crate::test_support::test_app_state();
    let mut db = test_db();
    let owner_id = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, owner_id);

    let gm_id = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world_id, gm_id, "GM");
    let player_id = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world_id, player_id, "Player");
    let stranger_id = insert_test_user(&mut db);

    // Two scenes in the same world, created by two different people.
    // Under the old rule each of them was an island.
    let owners_scene = insert_test_scene_named(&mut db, world_id, owner_id, "Owner's Scene");
    let gms_scene = insert_test_scene_named(&mut db, world_id, gm_id, "GM's Scene");

    let mut conn = state.pg.acquire().await.unwrap();
    assert!(
        is_dm_of_scene(&mut conn, gm_id, false, owners_scene)
            .await
            .unwrap(),
        "a member promoted to GM must be able to edit shapes on a scene the Owner created"
    );
    assert!(
        is_dm_of_scene(&mut conn, owner_id, false, gms_scene)
            .await
            .unwrap(),
        "the world's Owner must be able to edit shapes on a scene a GM created"
    );
    assert!(
        !is_dm_of_scene(&mut conn, player_id, false, owners_scene)
            .await
            .unwrap(),
        "a plain Player must not gain content authority from world membership"
    );
    assert!(
        !is_dm_of_scene(&mut conn, stranger_id, false, owners_scene)
            .await
            .unwrap(),
        "a non-member must not be able to edit shapes in this world at all"
    );
}

#[test]
fn shape_kind_round_trips_through_db_string_representation() {
    for kind in [
        GraphQLShapeKind::Stroke,
        GraphQLShapeKind::Rect,
        GraphQLShapeKind::Ellipse,
        GraphQLShapeKind::Line,
        GraphQLShapeKind::Text,
    ] {
        assert_eq!(GraphQLShapeKind::from_db_str(kind.as_db_str()), kind);
    }

    // Unknown stored values fall back to "stroke" rather than panicking.
    assert_eq!(
        GraphQLShapeKind::from_db_str("garbage"),
        GraphQLShapeKind::Stroke
    );
}

/// Verifies the `shapes` query's player-visibility filter (FR-009):
/// a non-owner caller must only see `visible_to_players = true`
/// shapes, while the scene owner sees everything regardless of the
/// flag. Runs entirely inside a transaction that is rolled back.
#[tokio::test]
async fn shapes_query_hides_gm_only_shapes_from_non_owners() {
    let state = crate::test_support::test_app_state();
    let mut tx = state.pg.begin().await.unwrap();

    let owner_id = uuid::Uuid::now_v7();
    let intruder_id = uuid::Uuid::now_v7();
    let world_id = uuid::Uuid::now_v7();
    let scene_id = uuid::Uuid::now_v7();
    let gm_only_shape_id = uuid::Uuid::now_v7();
    let player_visible_shape_id = uuid::Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();

    for (id, username) in [
        (owner_id, "shape-query-owner"),
        (intruder_id, "shape-query-intruder"),
    ] {
        sqlx::query!(
            "INSERT INTO users (id, username, password_hash, email, created_at, updated_at)
             VALUES ($1, $2, 'test-hash', $3, $4, $4)",
            id,
            format!("{username}-{id}"),
            format!("{username}-{id}@example.test"),
            now,
        )
        .execute(&mut *tx)
        .await
        .unwrap();
    }

    sqlx::query!(
        "INSERT INTO worlds (id, name, created_by, updated_by, created_at, updated_at)
         VALUES ($1, 'Shape Query Test World', $2, $2, $3, $3)",
        world_id,
        owner_id,
        now,
    )
    .execute(&mut *tx)
    .await
    .unwrap();

    sqlx::query!(
        "INSERT INTO scenes (scene_id, world_id, name, type, grid_size, grid_type, width, height,
             owner_id, created_at, updated_at)
         VALUES ($1, $2, 'Shape Query Test Scene', 'battlemap', 32, 'square', 1000, 1000,
             $3, $4, $4)",
        scene_id,
        world_id,
        owner_id,
        now,
    )
    .execute(&mut *tx)
    .await
    .unwrap();

    for (shape_id, kind, geometry, visible) in [
        (
            gm_only_shape_id,
            "rect",
            serde_json::json!({"x": 0, "y": 0, "w": 10, "h": 10}),
            false,
        ),
        (
            player_visible_shape_id,
            "ellipse",
            serde_json::json!({"x": 5, "y": 5, "rx": 3, "ry": 3}),
            true,
        ),
    ] {
        sqlx::query!(
            "INSERT INTO shapes (shape_id, scene_id, kind, geometry, visible_to_players,
                 created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $7)",
            shape_id,
            scene_id,
            kind,
            geometry,
            visible,
            owner_id,
            now,
        )
        .execute(&mut *tx)
        .await
        .unwrap();
    }

    // Owner sees both shapes (no visible_to_players filter applied).
    let owner_is_owner = sqlx::query_scalar!(
        "SELECT scene_id FROM scenes WHERE scene_id = $1 AND owner_id = $2 LIMIT 1",
        scene_id,
        owner_id,
    )
    .fetch_optional(&mut *tx)
    .await
    .unwrap()
    .is_some();
    assert!(owner_is_owner);
    let owner_visible_ids =
        sqlx::query_scalar!("SELECT shape_id FROM shapes WHERE scene_id = $1", scene_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(
        owner_visible_ids.len(),
        2,
        "the scene owner must see all shapes, including GM-only ones"
    );

    // Non-owner (intruder/player) sees only the visible_to_players shape.
    let intruder_is_owner = sqlx::query_scalar!(
        "SELECT scene_id FROM scenes WHERE scene_id = $1 AND owner_id = $2 LIMIT 1",
        scene_id,
        intruder_id,
    )
    .fetch_optional(&mut *tx)
    .await
    .unwrap()
    .is_some();
    assert!(!intruder_is_owner);
    let player_visible_ids = sqlx::query_scalar!(
        "SELECT shape_id FROM shapes WHERE scene_id = $1 AND visible_to_players = true",
        scene_id
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        player_visible_ids,
        vec![player_visible_shape_id],
        "a non-owner must only see visible_to_players = true shapes"
    );

    tx.rollback().await.unwrap();
}

// ---------------------------------------------------------------------------
// Spec 082: players draw, and edit only their own.
// ---------------------------------------------------------------------------

pub(crate) mod players_draw {
    use async_graphql::{Request, Variables};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::auth_middleware::AuthenticatedUser;
    use crate::state::AppState;
    use crate::test_support::pg::{
        insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    pub(crate) struct Table {
        pub state: AppState,
        pub owner: Uuid,
        pub world: Uuid,
        pub scene: Uuid,
        pub a: Uuid,
        pub b: Uuid,
    }

    /// A world with an Owner, two players (A and B) and one scene.
    pub(crate) fn table() -> Table {
        let state = test_app_state();
        let mut conn = test_db();
        let owner = insert_test_user(&mut conn);
        let world = insert_test_world(&mut conn, owner);
        insert_test_world_member(&mut conn, world, owner, "Owner");
        let scene = insert_test_scene(&mut conn, world, owner);
        let a = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world, a, "Player");
        let b = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world, b, "Player");
        drop(conn);
        Table {
            state,
            owner,
            world,
            scene,
            a,
            b,
        }
    }

    fn signed_in(user_id: Uuid, is_admin: bool) -> AuthenticatedUser {
        AuthenticatedUser {
            user_id,
            session_id: Uuid::now_v7(),
            expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
            is_admin,
            role: if is_admin { "Admin" } else { "User" }.to_string(),
            disabled: false,
        }
    }

    pub(crate) async fn run(
        state: &AppState,
        user: Uuid,
        is_admin: bool,
        document: &str,
        variables: Value,
    ) -> async_graphql::Response {
        let schema = async_graphql::Schema::build(
            crate::graphql::QueryRoot::default(),
            crate::graphql::MutationRoot::default(),
            crate::graphql::SubscriptionRoot,
        )
        .data(state.clone())
        .finish();
        schema
            .execute(
                Request::new(document)
                    .variables(Variables::from_json(variables))
                    .data(signed_in(user, is_admin)),
            )
            .await
    }

    pub(crate) fn data(response: async_graphql::Response) -> Value {
        assert!(response.errors.is_empty(), "{:?}", response.errors);
        response.data.into_json().unwrap()
    }

    const CREATE: &str = r#"mutation ($input: GraphQLCreateShapeInput!) {
        createShape(input: $input) { shapeId createdBy visibleToPlayers }
    }"#;
    const UPDATE: &str = r#"mutation ($id: UUID!, $input: GraphQLUpdateShapeInput!) {
        updateShape(shapeId: $id, input: $input) { shapeId geometry visibleToPlayers }
    }"#;
    const DELETE: &str = r#"mutation ($id: UUID!) { deleteShape(shapeId: $id) }"#;

    /// Draws a rectangle on the table's scene as `user`, answering its id.
    pub(crate) async fn draw(t: &Table, user: Uuid, visible: bool) -> Uuid {
        let answer = data(
            run(
                &t.state,
                user,
                false,
                CREATE,
                json!({ "input": {
                    "sceneId": t.scene, "kind": "RECT",
                    "geometry": { "x": 0, "y": 0, "w": 10, "h": 10 },
                    "visibleToPlayers": visible,
                }}),
            )
            .await,
        );
        answer["createShape"]["shapeId"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    }

    /// The row as stored, and the world's event count: what a refused write
    /// must leave exactly as it was.
    async fn snapshot(t: &Table, shape: Uuid) -> (Option<(Value, bool, Uuid)>, i64) {
        let row = sqlx::query!(
            "SELECT geometry, visible_to_players, updated_by FROM shapes
             WHERE shape_id = $1 LIMIT 1",
            shape
        )
        .fetch_optional(&t.state.pg)
        .await
        .unwrap()
        .map(|r| (r.geometry, r.visible_to_players, r.updated_by));
        let events = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM world_events WHERE world_id = $1"#,
            t.world
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        (row, events)
    }

    #[tokio::test]
    async fn a_player_draws_a_shape_that_is_theirs_and_always_visible() {
        let t = table();
        let answer = data(
            run(
                &t.state,
                t.a,
                false,
                CREATE,
                json!({ "input": {
                    "sceneId": t.scene, "kind": "RECT",
                    "geometry": { "x": 0, "y": 0, "w": 10, "h": 10 },
                    "visibleToPlayers": false,
                }}),
            )
            .await,
        );
        assert_eq!(answer["createShape"]["createdBy"], json!(t.a.to_string()));
        assert_eq!(
            answer["createShape"]["visibleToPlayers"],
            json!(true),
            "a player's shape is always visible to players"
        );
    }

    #[tokio::test]
    async fn a_player_moves_and_deletes_their_own_but_cannot_hide_it() {
        let t = table();
        let mine = draw(&t, t.a, true).await;

        let moved = data(
            run(
                &t.state,
                t.a,
                false,
                UPDATE,
                json!({ "id": mine, "input": {
                    "geometry": { "x": 5, "y": 5, "w": 10, "h": 10 },
                    "visibleToPlayers": false,
                }}),
            )
            .await,
        );
        assert_eq!(moved["updateShape"]["geometry"]["x"], json!(5));
        assert_eq!(moved["updateShape"]["visibleToPlayers"], json!(true));

        let deleted = data(run(&t.state, t.a, false, DELETE, json!({ "id": mine })).await);
        assert_eq!(deleted["deleteShape"], json!(true));
        assert!(snapshot(&t, mine).await.0.is_none());
    }

    #[tokio::test]
    async fn a_player_cannot_touch_the_gms_shape_or_another_players() {
        let t = table();
        let gms = data(
            run(
                &t.state,
                t.owner,
                false,
                CREATE,
                json!({ "input": {
                    "sceneId": t.scene, "kind": "RECT",
                    "geometry": { "x": 0, "y": 0 }, "visibleToPlayers": true,
                }}),
            )
            .await,
        )["createShape"]["shapeId"]
            .as_str()
            .unwrap()
            .parse::<Uuid>()
            .unwrap();
        let bs = draw(&t, t.b, true).await;

        for shape in [gms, bs] {
            let before = snapshot(&t, shape).await;
            let refused = run(
                &t.state,
                t.a,
                false,
                UPDATE,
                json!({ "id": shape, "input": { "geometry": { "x": 99, "y": 99 } } }),
            )
            .await;
            assert!(
                !refused.errors.is_empty(),
                "a player edited a shape not theirs"
            );
            let deleted = data(run(&t.state, t.a, false, DELETE, json!({ "id": shape })).await);
            assert_eq!(deleted["deleteShape"], json!(false));
            assert_eq!(
                snapshot(&t, shape).await,
                before,
                "a refusal must write nothing"
            );
        }
    }

    #[tokio::test]
    async fn a_player_whose_shapes_tool_was_taken_cannot_draw() {
        let t = table();
        let member = sqlx::query_scalar!(
            "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
            t.world,
            t.a,
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO world_authoring_tool_revocations (world_member_id, tool, revoked_by)
             VALUES ($1, 'shapes', $2)",
            member,
            t.owner,
        )
        .execute(&t.state.pg)
        .await
        .unwrap();

        let refused = run(
            &t.state,
            t.a,
            false,
            CREATE,
            json!({ "input": { "sceneId": t.scene, "kind": "RECT", "geometry": {} } }),
        )
        .await;
        assert!(!refused.errors.is_empty());
    }

    #[tokio::test]
    async fn a_stranger_cannot_draw() {
        let t = table();
        let stranger = insert_test_user(&mut test_db());
        let refused = run(
            &t.state,
            stranger,
            false,
            CREATE,
            json!({ "input": { "sceneId": t.scene, "kind": "RECT", "geometry": {} } }),
        )
        .await;
        assert!(!refused.errors.is_empty());
    }

    #[tokio::test]
    async fn the_gm_still_draws_hidden_shapes() {
        let t = table();
        let answer = data(
            run(
                &t.state,
                t.owner,
                false,
                CREATE,
                json!({ "input": {
                    "sceneId": t.scene, "kind": "RECT",
                    "geometry": {}, "visibleToPlayers": false,
                }}),
            )
            .await,
        );
        assert_eq!(answer["createShape"]["visibleToPlayers"], json!(false));
    }

    #[tokio::test]
    async fn a_paused_world_refuses_a_players_drawing() {
        let t = table();
        let operator = insert_test_user(&mut test_db());
        data(
            run(
                &t.state,
                operator,
                true,
                r#"mutation ($world: UUID!) {
                    pauseWorldPlay(worldId: $world, grounds: "spec 082") { alreadyPaused }
                }"#,
                json!({ "world": t.world }),
            )
            .await,
        );
        let refused = run(
            &t.state,
            t.a,
            false,
            CREATE,
            json!({ "input": { "sceneId": t.scene, "kind": "RECT", "geometry": {} } }),
        )
        .await;
        assert!(!refused.errors.is_empty());
        let drawn = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM shapes WHERE scene_id = $1"#,
            t.scene
        )
        .fetch_one(&t.state.pg)
        .await
        .unwrap();
        assert_eq!(drawn, 0);
    }
}
