use chrono::{TimeZone, Utc};
use uuid::Uuid;

use super::*;
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_app_state;

async fn write(conn: &mut sqlx::PgConnection, user: Uuid, bytes: i32, at: DateTime<Utc>) {
    sqlx::query!(
        "INSERT INTO content_ai_writes (kind, content_id, user_id, client_name, tool, bytes, at)
         VALUES ('lore', $1, $2, 'Test Assistant', 'writeLoreEntry', $3, $4)",
        Uuid::now_v7(),
        user,
        bytes,
        at,
    )
    .execute(conn)
    .await
    .unwrap();
}

#[tokio::test]
async fn usage_is_per_account_and_month_within_the_window_busiest_first() {
    let mut db = test_db();
    let (quiet, busy) = (insert_test_user(&mut db), insert_test_user(&mut db));
    let state = test_app_state();
    let mut conn = state.pg.acquire().await.expect("a connection");
    let conn = &mut *conn;
    let now = Utc.with_ymd_and_hms(2031, 3, 15, 12, 0, 0).unwrap();
    let this_month = Utc.with_ymd_and_hms(2031, 3, 2, 0, 0, 0).unwrap();
    let last_month = Utc.with_ymd_and_hms(2031, 2, 27, 23, 0, 0).unwrap();
    let too_old = Utc.with_ymd_and_hms(2030, 12, 31, 23, 0, 0).unwrap();
    write(conn, quiet, 100, this_month).await;
    write(conn, busy, 4_000, this_month).await;
    write(conn, busy, 1_000, this_month).await;
    write(conn, busy, 250, last_month).await;
    write(conn, busy, 9_999, too_old).await;

    let mine: Vec<_> = usage_by_account(conn, 3, now)
        .await
        .unwrap()
        .into_iter()
        .filter(|u| u.user.id == quiet || u.user.id == busy)
        .map(|u| (u.user.id, u.month, u.content_writes, u.bytes_written))
        .collect();
    assert_eq!(
        mine,
        vec![
            (busy, "2031-03".to_owned(), 2, 5_000),
            (quiet, "2031-03".to_owned(), 1, 100),
            (busy, "2031-02".to_owned(), 1, 250),
        ]
    );

    let one: Vec<_> = usage_by_account(conn, 1, now)
        .await
        .unwrap()
        .into_iter()
        .filter(|u| u.user.id == busy)
        .map(|u| u.month)
        .collect();
    assert_eq!(one, vec!["2031-03".to_owned()], "this month alone");
}
