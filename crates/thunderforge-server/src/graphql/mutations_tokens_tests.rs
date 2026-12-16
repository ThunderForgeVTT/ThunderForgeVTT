use super::*;
use sqlx::PgConnection;

/// Playtest 2026-09-10 P7: only a Game Master may hide a token's name from
/// players — and once it is hidden, no player's read of the token carries it,
/// while the Game Master's still does.
#[tokio::test]
async fn a_game_master_hides_a_name_and_no_player_read_carries_it() {
    use crate::test_support::pg::*;
    use crate::test_support::test_app_state;

    let state = test_app_state();
    let mut db = test_db();
    let owner_id = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, owner_id);
    let scene_id = insert_test_scene(&mut db, world_id, owner_id);
    let player_id = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world_id, player_id, "Player");
    let token_id = uuid::Uuid::now_v7();
    let now = Utc::now().naive_utc();
    let mut conn = state.pg.acquire().await.unwrap();
    sqlx::query!(
        "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, metadata,
                             created_at, updated_at)
         VALUES ($1, $2, 0.0, 0.0, 0.0, 1.0, $3, $4, $4)",
        token_id,
        scene_id,
        serde_json::json!({ "label": "The Lich" }),
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("a token to hide the name of");
    drop(conn);

    assert!(
        set_token_name_visibility_impl(&state, player_id, false, token_id, false)
            .await
            .is_err(),
        "a Player must not be able to hide a token's name"
    );
    let hidden = set_token_name_visibility_impl(&state, owner_id, false, token_id, false)
        .await
        .expect("the Game Master may hide it");
    assert!(!hidden.name_visible_to_players);

    let player_view =
        crate::graphql::token_art::token_with_art(&state, hidden.clone(), player_id, false)
            .await
            .expect("the player may read the token");
    assert!(
        !format!("{player_view:?}").contains("The Lich"),
        "no part of a player's read carries the hidden name: {player_view:?}"
    );
    let gm_view = crate::graphql::token_art::token_with_art(&state, hidden, owner_id, false)
        .await
        .expect("the Game Master may read the token");
    assert!(format!("{gm_view:?}").contains("The Lich"));
}

/// Every kind the client may send is accepted and stored verbatim.
#[test]
fn every_known_token_kind_is_accepted() {
    for kind in TokenKind::ALL {
        let parsed = parse_token_kind(Some(kind.as_stored()))
            .unwrap_or_else(|e| panic!("{kind:?} should parse: {e:?}"));
        assert_eq!(parsed, kind);
    }
}

/// Omitting the field is the column default, not an error.
#[test]
fn an_absent_kind_is_the_default_rather_than_a_refusal() {
    assert_eq!(parse_token_kind(None).unwrap(), TokenKind::Character);
    assert_eq!(TokenKind::Character.as_stored(), "character");
}

/// An unknown kind is refused rather than stored.
///
/// The alternative — falling back to a default — would put a token on the
/// board wearing the wrong meaning, and the Game Master would have no way
/// to tell. The error names the valid set so the caller can fix it.
#[test]
fn an_unknown_kind_is_refused_and_the_error_says_what_is_valid() {
    let err = parse_token_kind(Some("dragon"))
        .expect_err("an unknown kind must not be silently accepted");
    let message = err.message;
    assert!(
        message.contains("dragon"),
        "should name the bad value: {message}"
    );
    for kind in TokenKind::ALL {
        assert!(
            message.contains(kind.as_stored()),
            "should list {}: {message}",
            kind.as_stored()
        );
    }
}

/// Casing is not forgiven, deliberately.
///
/// These are stored values, not user input — the client sends what the
/// schema says. Accepting "NPC" here would mean two spellings reaching
/// the column and the renderer having to know about both.
#[test]
fn kind_matching_is_exact() {
    for wrong in ["NPC", "Character", "OBJECT", " npc"] {
        assert!(
            parse_token_kind(Some(wrong)).is_err(),
            "{wrong:?} must be refused"
        );
    }
}

/// Establishes a connection to the test database (see
/// `test_support::test_database_url`). Skips (rather than fails)
/// when no dev database is reachable, since this is a real-DB
/// integration test, not a unit test.
async fn try_connect() -> Option<PgConnection> {
    use sqlx::Connection as _;
    let url = crate::test_support::try_test_database_url()?;
    PgConnection::connect(&url).await.ok()
}

/// A user, a world and a scene, on `conn` (the caller's transaction, rolled
/// back when it is dropped): the shape the raw-SQL tests below all start from.
async fn seed_users(conn: &mut PgConnection, users: &[(uuid::Uuid, &str)]) -> sqlx::Result<()> {
    let now = chrono::Utc::now().naive_utc();
    for (id, username) in users {
        sqlx::query!(
            "INSERT INTO users (id, username, password_hash, email, created_at, updated_at)
             VALUES ($1, $2, 'test-hash', $3, $4, $4)",
            id,
            format!("{username}-{id}"),
            format!("{username}-{id}@example.test"),
            now,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn seed_world_and_scene(
    conn: &mut PgConnection,
    owner_id: uuid::Uuid,
    world_id: uuid::Uuid,
    world_name: &str,
    scene_id: uuid::Uuid,
    scene_name: &str,
) -> sqlx::Result<()> {
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO worlds (id, name, created_by, updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $3, $4, $4)",
        world_id,
        world_name,
        owner_id,
        now,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "INSERT INTO scenes (scene_id, world_id, name, type, grid_size, grid_type, width,
                             height, owner_id, created_at, updated_at)
         VALUES ($1, $2, $3, 'battlemap', 32, 'square', 1000, 1000, $4, $5, $5)",
        scene_id,
        world_id,
        scene_name,
        owner_id,
        now,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn seed_token(
    conn: &mut PgConnection,
    token_id: uuid::Uuid,
    scene_id: uuid::Uuid,
    xy: f64,
    owner_user_id: Option<uuid::Uuid>,
) -> sqlx::Result<()> {
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, owner_user_id,
                             created_at, updated_at)
         VALUES ($1, $2, $3, $3, 0.0, 1.0, $4, $5, $5)",
        token_id,
        scene_id,
        xy,
        owner_user_id,
        now,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The rule every token mutation (`create_token`/`update_token`/`delete_token`) now asks, in the one place they all ask
/// it: authority to author content on a scene is the caller's **world
/// role** — Owner or GM — not who happened to create the scene.
///
/// This replaces `token_mutations_are_scoped_to_scene_owner`, which asserted the old rule faithfully.
/// That rule was the bug: two people both holding GM authority in one
/// world, writing to one scene, had exactly half the writes refused,
/// because whichever of them had not created the scene was refused every
/// time. Both directions of that break are asserted below, along with the
/// two answers that must stay refusals — a GM's new authority must not
/// leak down to Players or out to non-members.
///
/// `move_own_token` is deliberately untouched by this and keeps its own,
/// stricter rule — see `move_own_token_filter_rejects_non_owner` below.
#[tokio::test]
async fn token_authority_follows_the_world_role_not_the_scene_creator() {
    use crate::test_support::pg::{
        insert_test_scene_named, insert_test_user, insert_test_world, insert_test_world_member,
        test_db,
    };
    use crate::world::twins::is_dm_of_scene;

    let Some(mut conn) = try_connect().await else {
        eprintln!(
            "skipping token_authority_follows_the_world_role_not_the_scene_creator: no test database reachable"
        );
        return;
    };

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

    assert!(
        is_dm_of_scene(&mut conn, gm_id, false, owners_scene)
            .await
            .unwrap(),
        "a member promoted to GM must be able to edit tokens on a scene the Owner created"
    );
    assert!(
        is_dm_of_scene(&mut conn, owner_id, false, gms_scene)
            .await
            .unwrap(),
        "the world's Owner must be able to edit tokens on a scene a GM created"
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
        "a non-member must not be able to edit tokens in this world at all"
    );
}

/// Spec 004 T026: a non-owning player's `move_own_token`-shaped filter
/// (owner_user_id = requester) must not match a token owned by someone
/// else, and the token's position must be unchanged afterward.
#[tokio::test]
async fn move_own_token_filter_rejects_non_owner() {
    use sqlx::Connection as _;
    let Some(mut conn) = try_connect().await else {
        eprintln!("skipping move_own_token_filter_rejects_non_owner: no test database reachable");
        return;
    };
    // Rolled back when dropped, as Diesel's `test_transaction` was.
    let mut tx = conn.begin().await.unwrap();

    let scene_owner_id = uuid::Uuid::now_v7();
    let controller_id = uuid::Uuid::now_v7();
    let intruder_id = uuid::Uuid::now_v7();
    let world_id = uuid::Uuid::now_v7();
    let scene_id = uuid::Uuid::now_v7();
    let token_id = uuid::Uuid::now_v7();

    seed_users(
        &mut tx,
        &[
            (scene_owner_id, "move-own-scene-owner"),
            (controller_id, "move-own-controller"),
            (intruder_id, "move-own-intruder"),
        ],
    )
    .await
    .unwrap();
    seed_world_and_scene(
        &mut tx,
        scene_owner_id,
        world_id,
        "Move Own Token Test World",
        scene_id,
        "Move Own Token Test Scene",
    )
    .await
    .unwrap();
    seed_token(&mut tx, token_id, scene_id, 5.0, Some(controller_id))
        .await
        .unwrap();

    // The intruder's move_own_token-shaped filter must match zero rows.
    let intruder_move_count = sqlx::query!(
        "UPDATE tokens SET x = 99.0, y = 99.0 WHERE token_id = $1 AND owner_user_id = $2",
        token_id,
        intruder_id,
    )
    .execute(&mut *tx)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(
        intruder_move_count, 0,
        "a non-controller's move filter must not match another player's token"
    );

    let position = sqlx::query!(
        "SELECT x, y FROM tokens WHERE token_id = $1 LIMIT 1",
        token_id
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        (position.x, position.y),
        (5.0, 5.0),
        "position must be unchanged after a rejected move"
    );

    // The real controller's filter must match exactly one row.
    let controller_move_count = sqlx::query!(
        "UPDATE tokens SET x = 10.0, y = 10.0 WHERE token_id = $1 AND owner_user_id = $2",
        token_id,
        controller_id,
    )
    .execute(&mut *tx)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(
        controller_move_count, 1,
        "the token's controller must be able to move it"
    );
}

/// Spec 004 T027: setting `is_primary = true` for a second token under
/// the same (scene_id, owner_user_id) must leave exactly one primary,
/// respecting the partial unique index `tokens_one_primary_per_owner_per_scene`.
#[tokio::test]
async fn setting_second_primary_replaces_the_first() {
    use sqlx::Connection as _;
    let Some(mut conn) = try_connect().await else {
        eprintln!("skipping setting_second_primary_replaces_the_first: no test database reachable");
        return;
    };
    let mut tx = conn.begin().await.unwrap();

    let scene_owner_id = uuid::Uuid::now_v7();
    let player_id = uuid::Uuid::now_v7();
    let world_id = uuid::Uuid::now_v7();
    let scene_id = uuid::Uuid::now_v7();
    let token_a_id = uuid::Uuid::now_v7();
    let token_b_id = uuid::Uuid::now_v7();

    seed_users(
        &mut tx,
        &[
            (scene_owner_id, "primary-test-scene-owner"),
            (player_id, "primary-test-player"),
        ],
    )
    .await
    .unwrap();
    seed_world_and_scene(
        &mut tx,
        scene_owner_id,
        world_id,
        "Primary Token Test World",
        scene_id,
        "Primary Token Test Scene",
    )
    .await
    .unwrap();
    for token_id in [token_a_id, token_b_id] {
        seed_token(&mut tx, token_id, scene_id, 0.0, Some(player_id))
            .await
            .unwrap();
    }

    // Mark token A primary first.
    sqlx::query!(
        "UPDATE tokens SET is_primary = true WHERE token_id = $1",
        token_a_id
    )
    .execute(&mut *tx)
    .await
    .unwrap();

    // Now replicate update_token's "clear prior primary" step before
    // marking token B primary (the actual mutation does this inside
    // one DB transaction; here we exercise the same two statements).
    sqlx::query!(
        "UPDATE tokens SET is_primary = false
         WHERE scene_id = $1 AND owner_user_id = $2 AND is_primary = true AND token_id <> $3",
        scene_id,
        player_id,
        token_b_id,
    )
    .execute(&mut *tx)
    .await
    .unwrap();

    sqlx::query!(
        "UPDATE tokens SET is_primary = true WHERE token_id = $1",
        token_b_id
    )
    .execute(&mut *tx)
    .await
    .unwrap();

    let primary_count = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM tokens
           WHERE scene_id = $1 AND owner_user_id = $2 AND is_primary = true"#,
        scene_id,
        player_id,
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        primary_count, 1,
        "exactly one primary token must remain for this owner"
    );

    let token_b_is_primary = sqlx::query_scalar!(
        "SELECT is_primary FROM tokens WHERE token_id = $1 LIMIT 1",
        token_b_id
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(token_b_is_primary, "token B must be the surviving primary");
}

/// The three states of `TokenUpdate::photo_url`, against a real
/// database, through the update `update_token` runs: skip, write, and
/// write NULL.
///
/// The clearing case is the one that did not exist before — a plain
/// `Option<String>` cannot express it, so a GM could replace token art
/// but never remove it.
#[tokio::test]
async fn token_photo_url_can_be_set_skipped_and_cleared() {
    use sqlx::Connection as _;
    let Some(mut conn) = try_connect().await else {
        eprintln!(
            "skipping token_photo_url_can_be_set_skipped_and_cleared: no test database reachable"
        );
        return;
    };
    let mut tx = conn.begin().await.unwrap();

    let owner_id = uuid::Uuid::now_v7();
    let world_id = uuid::Uuid::now_v7();
    let scene_id = uuid::Uuid::now_v7();
    let token_id = uuid::Uuid::now_v7();

    seed_users(&mut tx, &[(owner_id, "token-photo-owner")])
        .await
        .unwrap();
    seed_world_and_scene(
        &mut tx,
        owner_id,
        world_id,
        "Token Photo World",
        scene_id,
        "Token Photo Scene",
    )
    .await
    .unwrap();
    seed_token(&mut tx, token_id, scene_id, 0.0, None)
        .await
        .unwrap();

    async fn photo_of(conn: &mut PgConnection, token_id: uuid::Uuid) -> Option<String> {
        sqlx::query_scalar!(
            "SELECT photo_url FROM tokens WHERE token_id = $1 LIMIT 1",
            token_id
        )
        .fetch_one(conn)
        .await
        .unwrap()
    }

    // Always carries an `x`, both because that is the shape of a
    // real update (the client sends position with every change)
    // and because an update that sets nothing is refused
    // ("There are no changes to save").
    let update = |x: f64, photo_url| crate::models::TokenUpdate {
        actor_id: None,
        x: Some(x),
        y: None,
        rotation: None,
        scale: None,
        metadata: None,
        owner_user_id: None,
        is_primary: None,
        photo_url,
        token_type: None,
    };

    // Write.
    update_token_row(
        &mut tx,
        token_id,
        &update(1.0, Some(Some("/api/canvas-assets/abc.webp".to_string()))),
    )
    .await
    .unwrap();
    assert_eq!(
        photo_of(&mut tx, token_id).await,
        Some("/api/canvas-assets/abc.webp".to_string())
    );

    // Skip: a plain move must not disturb the art.
    update_token_row(&mut tx, token_id, &update(2.0, None))
        .await
        .unwrap();
    assert_eq!(
        photo_of(&mut tx, token_id).await,
        Some("/api/canvas-assets/abc.webp".to_string()),
        "an omitted photo_url must leave the column untouched"
    );

    // Clear.
    update_token_row(&mut tx, token_id, &update(3.0, Some(None)))
        .await
        .unwrap();
    assert_eq!(
        photo_of(&mut tx, token_id).await,
        None,
        "an explicit null photo_url must clear the column"
    );
}

/// Spec 045 US2: the walls get a say in a player's move, and the rows in the
/// database are what they get a say with.
///
/// The unit tests in `crate::movement` never touch a database, so nothing there
/// exercises loading a scene's walls or narrowing the server's `f64`
/// coordinates to the `f32` the shared geometry works in. This does.
#[tokio::test]
async fn a_wall_in_the_database_refuses_a_players_move_across_it() {
    use crate::test_support::pg::*;
    use crate::test_support::test_app_state;

    let state = test_app_state();
    let mut db = test_db();
    let owner_id = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, owner_id);
    let scene_id = insert_test_scene(&mut db, world_id, owner_id);
    let now = Utc::now().naive_utc();
    let mut conn = state.pg.acquire().await.unwrap();

    let token_id = uuid::Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, created_at, updated_at)
         VALUES ($1, $2, 0.0, -10.0, 0.0, 1.0, $3, $3)",
        token_id,
        scene_id,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("a token south of the wall");

    let wall_id = uuid::Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO walls (wall_id, scene_id, x1, y1, x2, y2, blocks_vision, blocks_movement,
                            door_state, created_by, updated_by, created_at, updated_at)
         VALUES ($1, $2, -50.0, 0.0, 50.0, 0.0, true, true, 'none', $3, $3, $4, $4)",
        wall_id,
        scene_id,
        owner_id,
        now,
    )
    .execute(&mut *conn)
    .await
    .expect("a wall across the board");

    let token = select_token(&mut conn, token_id)
        .await
        .expect("the token back")
        .expect("the token back");

    // North, straight through it.
    let refused = judge_against_walls(&mut conn, &token, 0.0, 10.0, None).await;
    let message = refused.expect_err("a wall is in the way").message;
    assert_eq!(message, crate::movement::BLOCKED_MESSAGE);
    // FR-019: the same sentence for every wall, saying nothing about doors —
    // a closed secret door stops a player exactly like this one.
    assert!(!message.to_lowercase().contains("door"), "{message}");

    // East, alongside it: the wall is there and is not in the way.
    assert!(
        judge_against_walls(&mut conn, &token, 20.0, -10.0, None)
            .await
            .is_ok(),
        "a move that crosses nothing must not be refused just because the \
         scene has walls"
    );

    // The long way round, declared: past the wall's end and back.
    let around = [
        GraphQLPathPoint { x: 60.0, y: -10.0 },
        GraphQLPathPoint { x: 60.0, y: 10.0 },
    ];
    assert!(
        judge_against_walls(&mut conn, &token, 0.0, 10.0, Some(&around))
            .await
            .is_ok(),
        "walking around a wall must be allowed, though the straight line \
         between the same two points is not"
    );
}

/// Spec 109 T043: a token mutation finishes on a pool of one connection.
///
/// A mutation that holds its connection and then asks the pool for another
/// waits on itself once every connection is held the same way: under the
/// authority storm, moves and Game Master drags came back "Failed to get DB
/// connection" after the checkout timeout. With one connection that wait is
/// certain, so a nested checkout fails here rather than under load.
#[tokio::test]
async fn token_mutations_finish_on_a_pool_of_one_connection() {
    use crate::auth_middleware::AuthenticatedUser;
    use crate::test_support::pg::*;
    use crate::test_support::{test_app_state, test_database_url};
    use async_graphql::Request;

    let mut state = test_app_state();
    state.pg = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .min_connections(0)
        .idle_timeout(None)
        .max_lifetime(None)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect_lazy(&test_database_url())
        .expect("a pool of one");
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);
    let scene_id = insert_test_scene(&mut db, world_id, gm);
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world_id, player, "Player");
    let token_id = uuid::Uuid::now_v7();
    db.run(move |c| {
        Box::pin(async move {
            let now = Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, metadata,
                                     created_at, updated_at, owner_user_id, is_primary)
                 VALUES ($1, $2, 0.0, 0.0, 0.0, 1.0, $3, $4, $4, $5, true)",
                token_id,
                scene_id,
                serde_json::json!({ "label": "Aria" }),
                now,
                player,
            )
            .execute(c)
            .await
        })
    })
    .expect("a player's token");

    let schema = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .finish();
    let ask = |user: uuid::Uuid, document: String| {
        schema.execute(Request::new(document).data(AuthenticatedUser {
            user_id: user,
            session_id: uuid::Uuid::now_v7(),
            expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
            is_admin: false,
            role: "Player".to_string(),
            disabled: false,
        }))
    };

    for (user, document) in [
        (
            gm,
            format!(
                "mutation {{ updateToken(tokenId: \"{token_id}\", input: {{ x: 50.0, y: 50.0 }}) {{ tokenId }} }}"
            ),
        ),
        (
            player,
            format!(
                "mutation {{ moveOwnToken(tokenId: \"{token_id}\", x: 60.0, y: 60.0) {{ tokenId }} }}"
            ),
        ),
        (
            player,
            format!(
                "mutation {{ setOwnPrimaryTokenPhoto(tokenId: \"{token_id}\", photoUrl: \"/a.webp\") {{ tokenId }} }}"
            ),
        ),
        (
            gm,
            format!(
                "mutation {{ setTokenNameVisibility(tokenId: \"{token_id}\", visible: false) {{ tokenId }} }}"
            ),
        ),
        (
            gm,
            format!(
                "mutation {{ createToken(input: {{ sceneId: \"{scene_id}\", x: 1.0, y: 1.0 }}) {{ tokenId }} }}"
            ),
        ),
    ] {
        let response = ask(user, document.clone()).await;
        assert!(
            response.errors.is_empty(),
            "{document} on a pool of one: {:?}",
            response.errors
        );
    }
}

/// Spec 109 T043: the authority storm, in miniature. Players move their own
/// tokens while the Game Master drags them, all at once, on a pool far
/// smaller than the number of requests: each waits its turn for a
/// connection, and none is refused for want of one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_storm_of_moves_on_a_small_pool_refuses_none() {
    use crate::auth_middleware::AuthenticatedUser;
    use crate::test_support::pg::*;
    use crate::test_support::{test_app_state, test_database_url};
    use async_graphql::Request;

    let mut state = test_app_state();
    state.pg = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .min_connections(0)
        .idle_timeout(None)
        .max_lifetime(None)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect_lazy(&test_database_url())
        .expect("a small pool");
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, gm);
    let scene_id = insert_test_scene(&mut db, world_id, gm);
    let mut seats = Vec::new();
    for _ in 0..5 {
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world_id, player, "Player");
        let token_id = uuid::Uuid::now_v7();
        db.run(move |c| {
            Box::pin(async move {
                let now = Utc::now().naive_utc();
                sqlx::query!(
                    "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, metadata,
                                         created_at, updated_at, owner_user_id, is_primary)
                     VALUES ($1, $2, 0.0, 0.0, 0.0, 1.0, $3, $4, $4, $5, true)",
                    token_id,
                    scene_id,
                    serde_json::json!({ "label": "Aria" }),
                    now,
                    player,
                )
                .execute(c)
                .await
            })
        })
        .expect("a player's token");
        seats.push((player, token_id));
    }

    let schema = async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state.clone())
    .finish();
    let mut asks = tokio::task::JoinSet::new();
    for n in 0..4 {
        for (player, token_id) in &seats {
            let (schema, player, token_id) = (schema.clone(), *player, *token_id);
            let x = 10.0 * f64::from(n + 1);
            for (user, document) in [
                (
                    player,
                    format!(
                        "mutation {{ moveOwnToken(tokenId: \"{token_id}\", x: {x:.1}, y: 0.0) {{ tokenId }} }}"
                    ),
                ),
                (
                    gm,
                    format!(
                        "mutation {{ updateToken(tokenId: \"{token_id}\", input: {{ y: {x:.1} }}) {{ tokenId }} }}"
                    ),
                ),
            ] {
                let schema = schema.clone();
                asks.spawn(async move {
                    let response = schema
                        .execute(Request::new(document.clone()).data(AuthenticatedUser {
                            user_id: user,
                            session_id: uuid::Uuid::now_v7(),
                            expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
                            is_admin: false,
                            role: "Player".to_string(),
                            disabled: false,
                        }))
                        .await;
                    (document, response.errors)
                });
            }
        }
    }
    let mut refused = Vec::new();
    while let Some(done) = asks.join_next().await {
        let (document, errors) = done.expect("the request ran");
        if !errors.is_empty() {
            refused.push(format!("{document}: {errors:?}"));
        }
    }
    assert!(
        refused.is_empty(),
        "{} refused: {refused:#?}",
        refused.len()
    );
}
