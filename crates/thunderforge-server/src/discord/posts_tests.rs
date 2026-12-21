//! Spec 123 T010: a post is queued once, only for a registered world, only
//! when the world chose that kind, and wakes the companion.

use std::time::Duration;

use sqlx::postgres::PgListener;
use thunderforge_discord_protocol::{PostChoices, PostKind, PostText, channels};
use uuid::Uuid;

use super::posts::queue_post;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::{own_connection, test_app_state};

async fn register(world: Uuid, choices: PostChoices, state: &str) {
    let mut conn = own_connection().await.unwrap();
    let channel = format!("c{}", Uuid::new_v4().simple());
    let broken = (state == "broken").then_some("channel_gone");
    sqlx::query!(
        "INSERT INTO discord_registrations (world_id, guild_id, channel_id, state, broken_reason, post_choices)
         VALUES ($1, 'g', $2, $3, $4, $5)",
        world,
        channel,
        state,
        broken,
        choices.to_json(),
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

fn world() -> Uuid {
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    insert_test_world(&mut db, owner)
}

fn key() -> String {
    format!("test:{}", Uuid::new_v4().simple())
}

#[tokio::test]
async fn a_happening_is_posted_once_and_wakes_the_companion() {
    let world = world();
    register(world, PostChoices::default(), "registered").await;
    let pool = test_app_state().pg;
    let mut listener = PgListener::connect_with(&pool).await.unwrap();
    listener.listen(channels::POSTS).await.unwrap();

    let key = key();
    let text = PostText::new("Mira rolled 17");
    let mut conn = own_connection().await.unwrap();
    let first = queue_post(&mut conn, world, &key, PostKind::Roll, &text)
        .await
        .unwrap()
        .expect("a registered world that posts rolls queues the roll");
    let again = queue_post(&mut conn, world, &key, PostKind::Roll, &text)
        .await
        .unwrap();
    assert_eq!(again, None, "the same happening is queued at most once");

    let heard = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let n = listener.recv().await.unwrap();
            if n.payload() == first.to_string() {
                break;
            }
        }
    })
    .await;
    assert!(heard.is_ok(), "the companion is woken with the post's id");

    let (kind, stored): (String, serde_json::Value) =
        sqlx::query_as("SELECT kind, text FROM discord_posts WHERE id = $1")
            .bind(first)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(kind, "roll");
    assert_eq!(stored, text.to_json());
}

#[tokio::test]
async fn nothing_is_queued_for_an_unregistered_or_broken_world() {
    let mut conn = own_connection().await.unwrap();
    let text = PostText::new("hello");

    let unregistered = world();
    assert_eq!(
        queue_post(&mut conn, unregistered, &key(), PostKind::Notice, &text)
            .await
            .unwrap(),
        None
    );

    let broken = world();
    register(broken, PostChoices::default(), "broken").await;
    assert_eq!(
        queue_post(&mut conn, broken, &key(), PostKind::Roll, &text)
            .await
            .unwrap(),
        None,
        "a broken registration is not posted to until it is fixed"
    );
}

#[tokio::test]
async fn only_the_kinds_the_world_chose_are_queued() {
    let world = world();
    register(
        world,
        PostChoices {
            rolls: false,
            sessions: true,
            recaps: false,
            joins: false,
        },
        "registered",
    )
    .await;
    let mut conn = own_connection().await.unwrap();
    let text = PostText::new("x");
    for (kind, expected) in [
        (PostKind::Roll, false),
        (PostKind::SessionStarted, true),
        (PostKind::SessionEnded, true),
        (PostKind::Recap, false),
        (PostKind::Joined, false),
        (PostKind::Notice, true),
    ] {
        let queued = queue_post(&mut conn, world, &key(), kind, &text)
            .await
            .unwrap();
        assert_eq!(queued.is_some(), expected, "{kind}");
    }
}
