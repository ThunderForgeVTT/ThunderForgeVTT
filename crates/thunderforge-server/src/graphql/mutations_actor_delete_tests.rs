//! Spec 118 T038: who may delete an actor, and what goes with it.

use uuid::Uuid;

use super::*;
use crate::test_support::db_sync;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

fn code(e: &Error) -> String {
    e.extensions
        .as_ref()
        .and_then(|x| x.get("code"))
        .map(|v| v.to_string().trim_matches('"').to_owned())
        .unwrap_or_default()
}

struct Table {
    state: AppState,
    gm: Uuid,
    world: Uuid,
    scene: Uuid,
    actor: Uuid,
}

fn table() -> Table {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "GM");
    let scene = insert_test_scene(&mut db, world, gm);
    let actor = insert_test_actor(&mut db, world, scene, gm);
    Table {
        state,
        gm,
        world,
        scene,
        actor,
    }
}

impl Table {
    fn token(&self) -> Uuid {
        let (scene, actor, owner) = (self.scene, self.actor, self.gm);
        let token_id = Uuid::now_v7();
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO tokens (token_id, scene_id, actor_id, x, y, owner_user_id)
                     VALUES ($1, $2, $3, 1.0, 1.0, $4)",
                    token_id,
                    scene,
                    actor,
                    owner,
                )
                .execute(&mut *c)
                .await
                .unwrap();
            })
        });
        token_id
    }

    fn player(&self, claim: bool) -> Uuid {
        let mut db = test_db();
        let user = insert_test_user(&mut db);
        insert_test_world_member(&mut db, self.world, user, "Player");
        let (actor, world) = (self.actor, self.world);
        let now = chrono::Utc::now().naive_utc();
        db_sync(move |c| {
            Box::pin(async move {
                if claim {
                    sqlx::query!(
                        "INSERT INTO world_actor_claims (actor_id, world_member_id)
                         SELECT $1, id FROM world_members WHERE world_id = $2 AND user_id = $3",
                        actor,
                        world,
                        user
                    )
                    .execute(&mut *c)
                    .await
                    .unwrap();
                } else {
                    sqlx::query!(
                        "INSERT INTO world_actor_permissions
                             (id, actor_id, user_id, level, created_at, updated_at)
                         VALUES ($1, $2, $3, 'Editor', $4, $4)",
                        Uuid::now_v7(),
                        actor,
                        user,
                        now
                    )
                    .execute(&mut *c)
                    .await
                    .unwrap();
                }
            })
        });
        user
    }

    async fn exists(&self) -> bool {
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM world_actors WHERE id = $1) AS "e!""#,
            self.actor
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap()
    }

    async fn events(&self, code: i32) -> Vec<serde_json::Value> {
        sqlx::query_scalar!(
            "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = $2",
            self.world,
            code
        )
        .fetch_all(&self.state.pg)
        .await
        .unwrap()
        .into_iter()
        .flatten()
        .collect()
    }
}

#[tokio::test]
async fn the_game_master_deletes_an_actor_with_its_tokens_and_it_is_announced() {
    let t = table();
    let token = t.token();
    assert!(
        delete_actor_impl(&t.state, t.gm, false, false, t.actor)
            .await
            .unwrap()
    );
    assert!(!t.exists().await);
    let left = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "n!" FROM tokens WHERE token_id = $1"#,
        token
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap();
    assert_eq!(left, 0);
    let tokens = t.events(EVENT_CODE_TOKEN_CHANGED).await;
    assert!(
        tokens
            .iter()
            .any(|e| e["action"] == "deleted" && e["token_id"] == serde_json::json!(token))
    );
    let access = t.events(EVENT_CODE_ACTOR_ACCESS_CHANGED).await;
    assert!(
        access
            .iter()
            .any(|e| e["action"] == "deleted" && e["actorId"] == serde_json::json!(t.actor))
    );
}

#[tokio::test]
async fn a_player_may_not_delete_even_their_own() {
    let t = table();
    let player = t.player(true);
    let refused = delete_actor_impl(&t.state, player, false, false, t.actor)
        .await
        .unwrap_err();
    assert_eq!(code(&refused), "FORBIDDEN");
    assert!(t.exists().await);
}

#[tokio::test]
async fn an_assistant_may_not_delete_a_claimed_or_held_actor() {
    let t = table();
    t.player(true);
    let refused = delete_actor_impl(&t.state, t.gm, false, true, t.actor)
        .await
        .unwrap_err();
    assert_eq!(code(&refused), "HELD");
    assert!(t.exists().await);

    let t = table();
    t.player(false);
    let refused = delete_actor_impl(&t.state, t.gm, false, true, t.actor)
        .await
        .unwrap_err();
    assert_eq!(code(&refused), "HELD");
}

#[tokio::test]
async fn an_assistant_may_delete_an_unheld_actor_and_the_game_master_a_held_one() {
    let t = table();
    assert!(
        delete_actor_impl(&t.state, t.gm, false, true, t.actor)
            .await
            .unwrap()
    );
    assert!(!t.exists().await);

    let t = table();
    t.player(true);
    assert!(
        delete_actor_impl(&t.state, t.gm, false, false, t.actor)
            .await
            .unwrap()
    );
    assert!(!t.exists().await);
}

#[tokio::test]
async fn an_unknown_actor_is_not_found() {
    let t = table();
    let refused = delete_actor_impl(&t.state, t.gm, false, false, Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(code(&refused), "NOT_FOUND");
}
