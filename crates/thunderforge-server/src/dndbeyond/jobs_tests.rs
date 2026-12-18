use serde_json::json;

use super::*;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::test_pool_of;

struct Fixture {
    pool: sqlx::PgPool,
    user: Uuid,
    world: Uuid,
    actor: Uuid,
}

fn fixture() -> Fixture {
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let scene = insert_test_scene(&mut db, world, user);
    let actor = insert_test_actor(&mut db, world, scene, user);
    Fixture {
        pool: test_pool_of(3),
        user,
        world,
        actor,
    }
}

fn new_job(f: &Fixture) -> NewJob {
    NewJob {
        user_id: f.user,
        world_id: f.world,
        actor_id: Some(f.actor),
        new_actor_label: None,
        character_id: 170033219,
        sheet_owner: "someone".into(),
        assistant_connection_id: None,
        assistant_client: None,
    }
}

async fn queue(f: &Fixture) -> Result<Uuid, InsertError> {
    let mut tx = f.pool.begin().await.unwrap();
    let id = insert(&mut tx, &new_job(f)).await?;
    tx.commit().await.unwrap();
    Ok(id)
}

#[tokio::test]
async fn a_job_walks_its_states_and_moves_are_conditional() {
    let f = fixture();
    let id = queue(&f).await.unwrap();
    let mut c = f.pool.acquire().await.unwrap();
    assert_eq!(load(&mut c, id).await.unwrap().unwrap().state, QUEUED);

    let claimed = claim(&mut c, Some(f.user)).await.unwrap().unwrap();
    assert_eq!((claimed.id, claimed.state.as_str()), (id, DOWNLOADING));
    assert!(claim(&mut c, Some(f.user)).await.unwrap().is_none(), "held");

    assert!(
        !advance(&mut c, id, QUEUED, PARSING).await.unwrap(),
        "wrong from"
    );
    assert!(advance(&mut c, id, DOWNLOADING, PARSING).await.unwrap());
    let until = Utc::now() + chrono::Duration::minutes(30);
    assert!(
        ready_for_review(
            &mut c,
            id,
            b"%PDF-x",
            &"a".repeat(64),
            &json!({}),
            &"b".repeat(64),
            until
        )
        .await
        .unwrap()
    );
    // Waiting for a person: not the worker's.
    assert!(claim(&mut c, Some(f.user)).await.unwrap().is_none());

    assert!(
        accept(&mut c, id, &json!({"overwritePlayState": false}))
            .await
            .unwrap()
    );
    assert!(!accept(&mut c, id, &json!({})).await.unwrap(), "once");
    assert!(
        cancel(&mut c, id).await.unwrap().is_none(),
        "too late to cancel"
    );
    let applying = claim(&mut c, Some(f.user)).await.unwrap().unwrap();
    assert_eq!(applying.state, IMPORTING);
    assert_eq!(
        applying.apply_input,
        Some(json!({"overwritePlayState": false}))
    );

    // `finish` needs a real import record: the worker tests apply one.
}

#[tokio::test]
async fn cancel_and_fail_drop_the_file() {
    let f = fixture();
    let id = queue(&f).await.unwrap();
    let mut c = f.pool.acquire().await.unwrap();
    claim(&mut c, Some(f.user)).await.unwrap();
    advance(&mut c, id, DOWNLOADING, PARSING).await.unwrap();
    let until = Utc::now() + chrono::Duration::minutes(30);
    ready_for_review(
        &mut c,
        id,
        b"%PDF-a",
        &"a".repeat(64),
        &json!({}),
        &"b".repeat(64),
        until,
    )
    .await
    .unwrap();
    assert_eq!(
        pdf_of(&mut c, id).await.unwrap().as_deref(),
        Some(&b"%PDF-a"[..])
    );
    assert!(cancel(&mut c, id).await.unwrap());
    let row = load(&mut c, id).await.unwrap().unwrap();
    assert_eq!(row.state, CANCELLED);
    assert!(
        pdf_of(&mut c, id).await.unwrap().is_none(),
        "the file goes with it"
    );

    let other = queue(&f).await.unwrap();
    assert!(fail(&mut c, other, "NOT_FOUND", "no sheet").await.unwrap());
    let row = load(&mut c, other).await.unwrap().unwrap();
    assert_eq!(
        (row.state.as_str(), row.reason_code.as_deref()),
        (FAILED, Some("NOT_FOUND"))
    );
}

#[tokio::test]
async fn limits_hold_per_person() {
    let f = fixture();
    for _ in 0..MAX_OPEN_PER_USER {
        queue(&f).await.unwrap();
    }
    assert!(matches!(queue(&f).await, Err(InsertError::TooManyOpen)));

    // Ending jobs frees the open limit, until the hour's limit is reached.
    let mut c = f.pool.acquire().await.unwrap();
    cancel_all_open(&mut c, Some(f.user)).await.unwrap();
    let mut started = MAX_OPEN_PER_USER;
    while started < MAX_PER_HOUR {
        let id = queue(&f).await.unwrap();
        cancel(&mut c, id).await.unwrap();
        started += 1;
    }
    assert!(matches!(queue(&f).await, Err(InsertError::TooManyThisHour)));
}

#[tokio::test]
async fn two_workers_never_take_the_same_job() {
    let f = fixture();
    let one = queue(&f).await.unwrap();
    let two = queue(&f).await.unwrap();
    let mut a = f.pool.begin().await.unwrap();
    let mut b = f.pool.begin().await.unwrap();
    let got_a = claim(&mut a, Some(f.user)).await.unwrap().unwrap().id;
    // A holds its row locked; B skips it and takes the other.
    let got_b = claim(&mut b, Some(f.user)).await.unwrap().unwrap().id;
    assert_ne!(got_a, got_b);
    let mut both = vec![got_a, got_b];
    both.sort();
    let mut want = vec![one, two];
    want.sort();
    assert_eq!(both, want);
    a.commit().await.unwrap();
    b.commit().await.unwrap();
}

#[tokio::test]
async fn the_sweep_expires_reviews_and_fails_silent_jobs() {
    let f = fixture();
    let review = queue(&f).await.unwrap();
    let mut c = f.pool.acquire().await.unwrap();
    claim(&mut c, Some(f.user)).await.unwrap();
    advance(&mut c, review, DOWNLOADING, PARSING).await.unwrap();
    let past = Utc::now() - chrono::Duration::minutes(1);
    ready_for_review(
        &mut c,
        review,
        b"%PDF-r",
        &"a".repeat(64),
        &json!({}),
        &"b".repeat(64),
        past,
    )
    .await
    .unwrap();
    let expired = expire_reviews(&mut c, Some(f.user)).await.unwrap();
    assert_eq!(expired, vec![Ended { id: review }]);
    assert!(pdf_of(&mut c, review).await.unwrap().is_none());

    let silent = queue(&f).await.unwrap();
    claim(&mut c, Some(f.user)).await.unwrap();
    sqlx::query!(
        "UPDATE dndbeyond_import_jobs SET heartbeat_at = now() - interval '10 minutes' WHERE id = $1",
        silent
    )
    .execute(&mut *c)
    .await
    .unwrap();
    let failed = fail_silent(&mut c, 120, Some(f.user)).await.unwrap();
    assert_eq!(failed.len(), 1);
    let row = load(&mut c, silent).await.unwrap().unwrap();
    assert_eq!(row.reason_code.as_deref(), Some("INTERRUPTED"));
}
