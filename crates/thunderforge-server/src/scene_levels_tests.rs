//! Levels against a real database: what the migration promises, what a Game
//! Master may and may not do to a floor, and — through the GraphQL schema
//! itself — that a player downstairs is not shown who is upstairs.

use super::*;
use crate::auth_middleware::AuthenticatedUser;
use crate::test_support::db_sync;
use crate::test_support::pg::{
    insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;
use async_graphql::Request;

/// A world with a Game Master and two players, and one scene.
pub(crate) struct Table {
    pub state: crate::state::AppState,
    pub gm: Uuid,
    pub ann: Uuid,
    pub ben: Uuid,
    pub world_id: Uuid,
    pub scene_id: Uuid,
    /// The level the scene was born with.
    pub ground: Uuid,
}

pub(crate) fn seat_a_table() -> Table {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);
    let scene_id = insert_test_scene(&mut db, world_id, gm);
    let ann = insert_test_user(&mut db);
    let ben = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world_id, ann, "Player");
    insert_test_world_member(&mut db, world_id, ben, "Player");
    let ground = db_sync(move |c| {
        Box::pin(async move { crate::world::twins::entry_level(c, scene_id).await })
    })
    .expect("a scene is born with an entry level");
    Table {
        state,
        gm,
        ann,
        ben,
        world_id,
        scene_id,
        ground,
    }
}

impl Table {
    /// A connection from the table's own pool.
    pub async fn conn(&self) -> sqlx::pool::PoolConnection<sqlx::Postgres> {
        self.state.pg.acquire().await.unwrap()
    }

    /// A level added by the Game Master.
    pub fn level(&self, name: &str) -> Uuid {
        let (gm, scene_id, name) = (self.gm, self.scene_id, name.to_string());
        db_sync(move |c| {
            Box::pin(async move {
                create_level(
                    c,
                    gm,
                    false,
                    scene_id,
                    NewLevel {
                        name,
                        ..NewLevel::default()
                    },
                )
                .await
                .map(|level| level.level_id)
                .map_err(|e| format!("{e:?}"))
            })
        })
        .expect("the Game Master adds a level")
    }

    /// A token owned by `owner`, on `level` when one is named and wherever
    /// the database puts it when not.
    pub fn token(&self, owner: Uuid, level: Option<Uuid>, at: (f64, f64)) -> Uuid {
        let scene_id = self.scene_id;
        let token_id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO tokens
                         (token_id, scene_id, x, y, rotation, scale, owner_user_id, level_id,
                          created_at, updated_at)
                     VALUES ($1, $2, $3, $4, 0.0, 1.0, $5, $6, $7, $7)",
                    token_id,
                    scene_id,
                    at.0,
                    at.1,
                    owner,
                    level,
                    now,
                )
                .execute(c)
                .await
            })
        })
        .expect("a token is placed");
        token_id
    }

    pub fn level_of_token(&self, token_id: Uuid) -> Uuid {
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT level_id FROM tokens WHERE token_id = $1 LIMIT 1",
                    token_id
                )
                .fetch_one(c)
                .await
            })
        })
        .unwrap()
    }

    /// Ask the real schema, as `user`.
    pub async fn ask(&self, user: Uuid, document: String) -> async_graphql::Response {
        async_graphql::Schema::build(
            crate::graphql::QueryRoot::default(),
            crate::graphql::MutationRoot::default(),
            crate::graphql::SubscriptionRoot,
        )
        .data(self.state.clone())
        .finish()
        .execute(Request::new(document).data(AuthenticatedUser {
            user_id: user,
            session_id: Uuid::now_v7(),
            expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
            is_admin: false,
            role: "Player".to_string(),
            disabled: false,
        }))
        .await
    }

    /// The token ids `user` is shown by `tokens(sceneId, levelId)`.
    pub async fn tokens_seen(&self, user: Uuid, level: Option<Uuid>) -> Vec<String> {
        let level = level.map_or(String::new(), |level| format!(", levelId: \"{level}\""));
        let response = self
            .ask(
                user,
                format!(
                    "{{ tokens(sceneId: \"{}\"{level}) {{ tokenId }} }}",
                    self.scene_id
                ),
            )
            .await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);
        response.data.into_json().unwrap()["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|token| token["tokenId"].as_str().unwrap().to_string())
            .collect()
    }
}

fn why<T: std::fmt::Debug>(result: Result<T, LevelError>) -> String {
    match result {
        Err(LevelError::Refused(why)) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[tokio::test]
async fn every_scene_has_exactly_one_entry_level_and_new_things_land_on_it() {
    let t = seat_a_table();
    let mut conn = t.conn().await;

    // The invariant the migration's backfill and its trigger both exist
    // for, asked of every scene in the database, not only this one.
    let offenders = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM scenes s WHERE
           (SELECT count(*) FROM scene_levels l WHERE l.scene_id = s.scene_id AND l.is_entry) <> 1"#
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(offenders, 0, "every scene has exactly one entry level");

    let ground = sqlx::query!(
        "SELECT name, sort_order FROM scene_levels WHERE level_id = $1 LIMIT 1",
        t.ground
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!((ground.name.as_str(), ground.sort_order), ("Ground", 0));

    // Writers that predate levels name none. They land on the entry level,
    // even when it is no longer the lowest floor.
    t.level("Loft");
    let token = t.token(t.ann, None, (10.0, 10.0));
    assert_eq!(t.level_of_token(token), t.ground);

    let wall_level = sqlx::query_scalar!(
        "INSERT INTO walls (scene_id, x1, y1, x2, y2, created_by, updated_by)
         VALUES ($1, 0.0, 0.0, 10.0, 0.0, $2, $2)
         RETURNING level_id",
        t.scene_id,
        t.gm,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(wall_level, t.ground);
}

#[tokio::test]
async fn only_a_game_master_makes_levels_and_only_twelve() {
    let t = seat_a_table();
    let mut conn = t.conn().await;
    let new = |name: &str| NewLevel {
        name: name.to_string(),
        ..NewLevel::default()
    };

    assert_eq!(
        why(create_level(&mut conn, t.ann, false, t.scene_id, new("Loft")).await),
        "Only the Game Master may change a scene's levels"
    );
    assert_eq!(
        why(create_level(&mut conn, t.gm, false, t.scene_id, new("  ")).await),
        "A level needs a name"
    );

    // Eleven more on top of the one the scene was born with.
    for floor in 1..MAX_LEVELS_PER_SCENE {
        let level = create_level(
            &mut conn,
            t.gm,
            false,
            t.scene_id,
            new(&format!("Floor {floor}")),
        )
        .await
        .expect("up to twelve");
        assert_eq!(i64::from(level.sort_order), floor, "each goes on top");
        assert!(!level.is_entry);
    }
    assert_eq!(
        why(create_level(&mut conn, t.gm, false, t.scene_id, new("Thirteenth")).await),
        "A scene has at most 12 levels"
    );
}

#[tokio::test]
async fn a_level_is_not_deleted_while_it_is_the_last_the_entry_or_stood_upon() {
    let t = seat_a_table();
    let mut conn = t.conn().await;

    assert_eq!(
        why(delete_level(&mut conn, t.gm, false, t.ground).await),
        "A scene keeps at least one level"
    );

    let loft = t.level("Loft");
    assert_eq!(
        why(delete_level(&mut conn, t.gm, false, t.ground).await),
        "This is the scene's entry level. Make another level the entry before deleting it"
    );
    assert_eq!(
        why(delete_level(&mut conn, t.ann, false, loft).await),
        "Only the Game Master may change a scene's levels"
    );

    let token = t.token(t.ann, Some(loft), (5.0, 5.0));
    sqlx::query!(
        "INSERT INTO walls (scene_id, level_id, x1, y1, x2, y2, created_by, updated_by)
         VALUES ($1, $2, 0.0, 0.0, 10.0, 0.0, $3, $3)",
        t.scene_id,
        loft,
        t.gm,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        why(delete_level(&mut conn, t.gm, false, loft).await),
        "Move the tokens off this level before deleting it"
    );

    // Carried downstairs, the floor can go — and its scenery goes with it,
    // while the token is still on the board.
    move_tokens_to_level(&mut conn, t.gm, false, &[token], t.ground, None)
        .await
        .unwrap();
    delete_level(&mut conn, t.gm, false, loft)
        .await
        .expect("an empty upper floor is deleted");
    let left = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM scene_levels WHERE scene_id = $1"#,
        t.scene_id
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(left, 1);
    let walls_left = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM walls WHERE scene_id = $1"#,
        t.scene_id
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(walls_left, 0, "a floor's walls go with it");
    assert_eq!(t.level_of_token(token), t.ground);
}

/// The scene's own board: width, height and light.
async fn board(conn: &mut PgConnection, scene_id: Uuid) -> (i32, i32, String) {
    let row = sqlx::query!(
        "SELECT width, height, ambient_light FROM scenes WHERE scene_id = $1 LIMIT 1",
        scene_id
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (row.width, row.height, row.ambient_light)
}

#[tokio::test]
async fn the_entry_level_and_the_scene_stay_one_board() {
    let t = seat_a_table();
    let mut conn = t.conn().await;

    // Editing the entry level edits the scene.
    let ground = update_level(
        &mut conn,
        t.gm,
        false,
        t.ground,
        LevelChanges {
            name: Some("Taproom".to_string()),
            width: Some(640),
            ambient_light: Some("Dim".to_string()),
            ..LevelChanges::default()
        },
    )
    .await
    .unwrap();
    assert_eq!((ground.name.as_str(), ground.width), ("Taproom", 640));
    assert_eq!(ground.ambient_light, "dim");
    let (width, _, light) = board(&mut conn, t.scene_id).await;
    assert_eq!((width, light.as_str()), (640, "dim"));

    // Editing another level does not.
    let cellar = t.level("Cellar");
    update_level(
        &mut conn,
        t.gm,
        false,
        cellar,
        LevelChanges {
            width: Some(320),
            ambient_light: Some("dark".to_string()),
            ..LevelChanges::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(board(&mut conn, t.scene_id).await.0, 640);

    // Making it the entry brings its board to the scene, and leaves one entry.
    let now_entry = update_level(
        &mut conn,
        t.gm,
        false,
        cellar,
        LevelChanges {
            make_entry: true,
            ..LevelChanges::default()
        },
    )
    .await
    .unwrap();
    assert!(now_entry.is_entry);
    let (width, _, light) = board(&mut conn, t.scene_id).await;
    assert_eq!((width, light.as_str()), (320, "dark"));
    assert_eq!(
        crate::world::twins::entry_level(&mut conn, t.scene_id)
            .await
            .unwrap(),
        cellar
    );
    // The old entry keeps the board it had.
    let taproom = load_level(&mut conn, t.ground).await.unwrap();
    assert_eq!((taproom.is_entry, taproom.width), (false, 640));

    assert_eq!(
        why(update_level(
            &mut conn,
            t.gm,
            false,
            cellar,
            LevelChanges {
                ambient_light: Some("gloomy".to_string()),
                ..LevelChanges::default()
            },
        )
        .await),
        "A level's light is bright, dim or dark"
    );
    assert_eq!(
        why(update_level(
            &mut conn,
            t.gm,
            false,
            cellar,
            LevelChanges {
                background_asset_id: Some(Uuid::now_v7()),
                ..LevelChanges::default()
            },
        )
        .await),
        "That image is not in this world"
    );
}

#[tokio::test]
async fn levels_are_reordered_only_by_naming_all_of_them() {
    let t = seat_a_table();
    let mut conn = t.conn().await;
    let loft = t.level("Loft");
    let roof = t.level("Roof");

    assert_eq!(
        why(reorder_levels(&mut conn, t.gm, false, t.scene_id, &[roof, loft]).await),
        "Name every level of the scene once, in the order you want"
    );
    assert_eq!(
        why(reorder_levels(&mut conn, t.gm, false, t.scene_id, &[roof, loft, loft]).await),
        "Name every level of the scene once, in the order you want"
    );

    let order: Vec<Uuid> =
        reorder_levels(&mut conn, t.gm, false, t.scene_id, &[roof, t.ground, loft])
            .await
            .unwrap()
            .into_iter()
            .map(|level| level.level_id)
            .collect();
    assert_eq!(order, vec![roof, t.ground, loft]);
    assert_eq!(
        crate::world::twins::entry_level(&mut conn, t.scene_id)
            .await
            .unwrap(),
        t.ground,
        "order and entry are separate facts"
    );
}

#[tokio::test]
async fn a_game_master_carries_tokens_between_levels_with_their_lights() {
    let t = seat_a_table();
    let mut conn = t.conn().await;
    let loft = t.level("Loft");
    let ann = t.token(t.ann, None, (100.0, 100.0));
    let ben = t.token(t.ben, None, (200.0, 100.0));

    // A torch in Ann's hand. Placed without a level, it takes hers.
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
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    assert_eq!(
        why(move_tokens_to_level(&mut conn, t.ann, false, &[ann], loft, None).await),
        "Only the Game Master may change a scene's levels"
    );

    // A token from another scene is not carried anywhere.
    let elsewhere = crate::test_support::pg::insert_test_scene_named(
        &mut test_db(),
        t.world_id,
        t.gm,
        "Elsewhere",
    );
    let stranger = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale)
         VALUES ($1, $2, 0.0, 0.0, 0.0, 1.0)",
        stranger,
        elsewhere,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        why(move_tokens_to_level(&mut conn, t.gm, false, &[ann, stranger], loft, None).await),
        "Every token must be in the same scene as the level"
    );
    assert_eq!(
        t.level_of_token(ann),
        t.ground,
        "a refused move moves nobody"
    );

    // Both, to one point: they arrive beside each other, not stacked.
    let moved = move_tokens_to_level(
        &mut conn,
        t.gm,
        false,
        &[ann, ben],
        loft,
        Some((400.0, 400.0)),
    )
    .await
    .unwrap();
    assert_eq!(moved.len(), 2);
    assert!(moved.iter().all(|token| token.level_id == loft));
    assert_eq!((moved[0].x, moved[0].y), (400.0, 400.0));
    assert_ne!((moved[1].x, moved[1].y), (400.0, 400.0));

    let lit = sqlx::query!(
        "SELECT level_id, x, y FROM light_sources WHERE light_id = $1 LIMIT 1",
        torch
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        (lit.level_id, lit.x, lit.y),
        (loft, 400.0, 400.0),
        "the torch went up too"
    );

    let counts = token_counts(&mut conn, t.scene_id).await.unwrap();
    assert_eq!(counts.get(&loft), Some(&2));
    assert_eq!(counts.get(&t.ground), None);
}

#[tokio::test]
async fn a_player_downstairs_is_not_shown_who_is_upstairs() {
    let t = seat_a_table();
    let loft = t.level("Loft");
    let ann = t.token(t.ann, Some(loft), (10.0, 10.0)).to_string();
    let ben = t.token(t.ben, None, (10.0, 10.0)).to_string();

    // Ben, downstairs: himself, and nothing of the loft however he asks.
    assert_eq!(t.tokens_seen(t.ben, None).await, vec![ben.clone()]);
    assert_eq!(
        t.tokens_seen(t.ben, Some(t.ground)).await,
        vec![ben.clone()]
    );
    assert!(t.tokens_seen(t.ben, Some(loft)).await.is_empty());
    assert!(
        t.tokens_seen(t.ben, Some(Uuid::now_v7())).await.is_empty(),
        "a floor that does not exist reads the same as one that is not his"
    );

    // Ann, upstairs: herself, and — because she is not on it — not the
    // ground floor either, entry level though it is.
    assert_eq!(t.tokens_seen(t.ann, None).await, vec![ann.clone()]);
    assert!(t.tokens_seen(t.ann, Some(t.ground)).await.is_empty());

    // The Game Master sees both floors, one at a time.
    assert_eq!(t.tokens_seen(t.gm, None).await, vec![ben.clone()]);
    assert_eq!(t.tokens_seen(t.gm, Some(loft)).await, vec![ann.clone()]);

    // And the list of floors says the same thing.
    let levels = async |user: Uuid| {
        let response = t
            .ask(
                user,
                format!(
                    "{{ sceneLevels(sceneId: \"{}\") {{ levelId name tokenCount }} }}",
                    t.scene_id
                ),
            )
            .await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);
        response.data.into_json().unwrap()["sceneLevels"].clone()
    };
    assert_eq!(
        levels(t.ben).await,
        serde_json::json!([{ "levelId": t.ground.to_string(), "name": "Ground", "tokenCount": null }])
    );
    assert_eq!(
        levels(t.ann).await,
        serde_json::json!([{ "levelId": loft.to_string(), "name": "Loft", "tokenCount": null }])
    );
    assert_eq!(
        levels(t.gm).await,
        serde_json::json!([
            { "levelId": t.ground.to_string(), "name": "Ground", "tokenCount": 1 },
            { "levelId": loft.to_string(), "name": "Loft", "tokenCount": 1 },
        ])
    );
}

#[tokio::test]
async fn the_level_mutations_are_in_the_schema_and_refuse_a_player() {
    let t = seat_a_table();
    let create = format!(
        "mutation {{ createSceneLevel(input: {{ sceneId: \"{}\", name: \"Loft\" }}) \
         {{ levelId sortOrder isEntry tokenCount backgroundUrl }} }}",
        t.scene_id
    );

    let refused = t.ask(t.ann, create.clone()).await;
    assert_eq!(
        refused.errors[0].message,
        "Only the Game Master may change a scene's levels"
    );

    let made = t.ask(t.gm, create).await;
    assert!(made.errors.is_empty(), "{:?}", made.errors);
    let made = made.data.into_json().unwrap();
    let loft = made["createSceneLevel"]["levelId"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(made["createSceneLevel"]["sortOrder"], 1);
    assert_eq!(made["createSceneLevel"]["tokenCount"], 0);

    let token = t.token(t.ann, None, (10.0, 10.0));
    let lift = format!(
        "mutation {{ moveTokensToLevel(tokenIds: [\"{token}\"], levelId: \"{loft}\", x: 64, y: 64) \
         {{ tokenId levelId x y }} }}"
    );
    assert!(!t.ask(t.ann, lift.clone()).await.errors.is_empty());
    let lifted = t.ask(t.gm, lift).await;
    assert!(lifted.errors.is_empty(), "{:?}", lifted.errors);
    assert_eq!(
        lifted.data.into_json().unwrap()["moveTokensToLevel"][0]["levelId"],
        loft
    );

    let delete = format!("mutation {{ deleteSceneLevel(levelId: \"{loft}\") }}");
    assert_eq!(
        t.ask(t.gm, delete).await.errors[0].message,
        "Move the tokens off this level before deleting it"
    );
}

#[tokio::test]
async fn copying_a_scene_copies_its_levels_and_keeps_things_on_them() {
    let t = seat_a_table();
    let mut conn = t.conn().await;
    let loft = t.level("Loft");
    update_level(
        &mut conn,
        t.gm,
        false,
        t.ground,
        LevelChanges {
            name: Some("Taproom".to_string()),
            ..LevelChanges::default()
        },
    )
    .await
    .unwrap();
    for (level, x) in [(t.ground, 1.0), (loft, 2.0)] {
        sqlx::query!(
            "INSERT INTO walls (scene_id, level_id, x1, y1, x2, y2, created_by, updated_by)
             VALUES ($1, $2, $3, 0.0, $3, 10.0, $4, $4)",
            t.scene_id,
            level,
            x,
            t.gm,
        )
        .execute(&mut *conn)
        .await
        .unwrap();
    }

    let mut ctx = crate::collections::copy::CopyContext {
        destination_world_id: t.world_id,
        user_id: t.gm,
        ability_map: Default::default(),
        item_map: Default::default(),
        actor_map: Default::default(),
        lore_map: Default::default(),
        scene_map: Default::default(),
        created: Vec::new(),
        notes: Vec::new(),
    };
    // Spec 109: `copy_scene` belongs to another area and still takes the
    // old connection, so it gets one of its own.
    let mut copier =
        crate::test_support::try_test_connection().expect("a connection for copy_scene");
    crate::collections::scene_copy::copy_scene(&mut copier, &mut ctx, t.scene_id)
        .unwrap_or_else(|_| panic!("the scene copies"));
    let copy = ctx.scene_map[&t.scene_id];

    let levels = sqlx::query!(
        "SELECT level_id, name, sort_order, is_entry FROM scene_levels
         WHERE scene_id = $1 ORDER BY sort_order ASC",
        copy
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        levels
            .iter()
            .map(|level| (level.name.as_str(), level.sort_order, level.is_entry))
            .collect::<Vec<_>>(),
        vec![("Taproom", 0, true), ("Loft", 1, false)]
    );
    assert!(
        levels
            .iter()
            .all(|level| level.level_id != t.ground && level.level_id != loft),
        "the copy has levels of its own"
    );

    // Each wall is on the copy's counterpart of the floor it was on.
    let placed: Vec<(f64, Uuid)> = sqlx::query!(
        "SELECT x1, level_id FROM walls WHERE scene_id = $1 ORDER BY x1 ASC",
        copy
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|row| (row.x1, row.level_id))
    .collect();
    assert_eq!(
        placed,
        vec![(1.0, levels[0].level_id), (2.0, levels[1].level_id)]
    );
}
