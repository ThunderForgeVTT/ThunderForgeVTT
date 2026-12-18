//! The store, and the row-level security under it (ADR-125 section 4): the
//! cross-user test runs under `SET LOCAL ROLE` to a role that is neither a
//! superuser nor `BYPASSRLS`, so it means something in a test database that
//! connects as `postgres`.

use secrecy::ExposeSecret as _;

use super::*;
use crate::secret_sealer::{MasterKeys, StopgapSealer};
use crate::test_support::pg::{insert_test_user, test_db};
use crate::test_support::test_pool_of;

fn sealer() -> StopgapSealer {
    StopgapSealer::new(
        MasterKeys::from_lookup(|k| (k == "MASTER_KEY").then(|| "07".repeat(32)))
            .unwrap()
            .unwrap(),
    )
}

/// A role that row-level security applies to, with rights on the table only.
async fn probe_role(pool: &PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    for sql in [
        "DO $$ BEGIN
            CREATE ROLE tf_rls_probe NOLOGIN NOSUPERUSER NOBYPASSRLS NOINHERIT;
         EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
         END $$",
        "GRANT USAGE ON SCHEMA public TO tf_rls_probe",
        "GRANT SELECT, INSERT, UPDATE, DELETE ON user_credentials TO tf_rls_probe",
    ] {
        sqlx::raw_sql(sql).execute(&mut *conn).await.unwrap();
    }
}

/// A transaction under the probe role, acting for `user` (or for nobody).
async fn as_probe(pool: &PgPool, user: Option<Uuid>) -> Transaction<'static, Postgres> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql("SET LOCAL ROLE tf_rls_probe")
        .execute(&mut *tx)
        .await
        .unwrap();
    if let Some(user) = user {
        set_current_user(&mut tx, user).await.unwrap();
    }
    tx
}

#[tokio::test]
async fn saving_returns_metadata_and_the_job_gets_the_value() {
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let pool = test_pool_of(2);
    let s = sealer();
    let value = SecretString::from("cobalt-value-ABCD1234");
    let meta = save(&pool, &s, user, DNDBEYOND_SESSION, &value)
        .await
        .unwrap();
    assert_eq!(meta.kind, DNDBEYOND_SESSION);
    assert_eq!(meta.hint, "••••1234");
    assert!(meta.last_used_at.is_none());

    let back = take_for_use(&pool, &s, user, DNDBEYOND_SESSION)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(back.expose_secret(), "cobalt-value-ABCD1234");
    let after = meta_of(&pool, user).await.unwrap();
    assert!(after.last_used_at.is_some());

    mark_refused(&pool, user, DNDBEYOND_SESSION).await.unwrap();
    assert!(meta_of(&pool, user).await.unwrap().refused_at.is_some());
    assert!(
        take_for_use(&pool, &s, user, DNDBEYOND_SESSION)
            .await
            .unwrap()
            .is_none(),
        "a refused session is not used again"
    );

    // Saving again clears the refusal.
    save(
        &pool,
        &s,
        user,
        DNDBEYOND_SESSION,
        &SecretString::from("new-one-WXYZ"),
    )
    .await
    .unwrap();
    let again = meta_of(&pool, user).await.unwrap();
    assert!(again.refused_at.is_none());
    assert_eq!(again.hint, "••••WXYZ");

    assert!(delete(&pool, user, DNDBEYOND_SESSION).await.unwrap());
    assert!(meta_of(&pool, user).await.is_none());
    assert!(!delete(&pool, user, DNDBEYOND_SESSION).await.unwrap());
}

async fn meta_of(pool: &PgPool, user: Uuid) -> Option<CredentialMeta> {
    meta(pool, user, DNDBEYOND_SESSION).await.unwrap()
}

#[tokio::test]
async fn the_stored_bytes_are_not_the_value() {
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let pool = test_pool_of(2);
    save(
        &pool,
        &sealer(),
        user,
        DNDBEYOND_SESSION,
        &SecretString::from("plain-cookie-text"),
    )
    .await
    .unwrap();
    let mut tx = begin_as(&pool, user).await.unwrap();
    let (sealed, hint): (Vec<u8>, String) =
        sqlx::query_as("SELECT sealed, hint FROM user_credentials WHERE user_id = $1")
            .bind(user)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(!sealed.windows(5).any(|w| w == b"plain"));
    assert!(!hint.contains("plain"));
}

#[tokio::test]
async fn one_user_cannot_read_change_or_delete_anothers_row() {
    let mut db = test_db();
    let (a, b) = (insert_test_user(&mut db), insert_test_user(&mut db));
    let pool = test_pool_of(2);
    probe_role(&pool).await;
    let s = sealer();
    save(
        &pool,
        &s,
        a,
        DNDBEYOND_SESSION,
        &SecretString::from("a-value"),
    )
    .await
    .unwrap();
    save(
        &pool,
        &s,
        b,
        DNDBEYOND_SESSION,
        &SecretString::from("b-value"),
    )
    .await
    .unwrap();

    let mut tx = as_probe(&pool, Some(a)).await;
    // The module's own queries name the owner; asked for B while acting for A,
    // row-level security answers nothing.
    assert!(
        meta_in(&mut tx, b, DNDBEYOND_SESSION)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        meta_in(&mut tx, a, DNDBEYOND_SESSION)
            .await
            .unwrap()
            .is_some()
    );
    // And with no owner in the query at all, only A's row is visible.
    let seen: Vec<Uuid> = sqlx::query_scalar("SELECT user_id FROM user_credentials")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, vec![a]);
    let changed = sqlx::query("UPDATE user_credentials SET hint = 'x' WHERE user_id = $1")
        .bind(b)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(changed.rows_affected(), 0);
    assert!(!delete_in(&mut tx, b, DNDBEYOND_SESSION).await.unwrap());
    // Writing a row for B while acting for A is refused outright.
    let forged = save_in(&mut tx, b, "dndbeyond_session", b"x", "x").await;
    assert!(forged.is_err());
    drop(tx);

    // A transaction that said nobody sees nothing.
    let mut tx = as_probe(&pool, None).await;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM user_credentials")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
    drop(tx);

    // B's row is untouched.
    let b_value = take_for_use(&pool, &s, b, DNDBEYOND_SESSION)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(b_value.expose_secret(), "b-value");
}

#[tokio::test]
async fn a_value_copied_onto_another_users_row_does_not_open() {
    let mut db = test_db();
    let (a, b) = (insert_test_user(&mut db), insert_test_user(&mut db));
    let pool = test_pool_of(2);
    let s = sealer();
    save(
        &pool,
        &s,
        a,
        DNDBEYOND_SESSION,
        &SecretString::from("a-only"),
    )
    .await
    .unwrap();
    save(&pool, &s, b, DNDBEYOND_SESSION, &SecretString::from("b"))
        .await
        .unwrap();
    // Copy A's blob onto B's row, as someone with the database might.
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query(
        "UPDATE user_credentials SET sealed = (SELECT sealed FROM user_credentials WHERE user_id = $1)
         WHERE user_id = $2",
    )
    .bind(a)
    .bind(b)
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    let opened = take_for_use(&pool, &s, b, DNDBEYOND_SESSION).await;
    assert!(matches!(
        opened,
        Err(CredentialError::Seal(SealError::Tampered))
    ));
}

#[tokio::test]
async fn deleting_the_account_deletes_its_credentials() {
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let pool = test_pool_of(2);
    save(
        &pool,
        &sealer(),
        user,
        DNDBEYOND_SESSION,
        &SecretString::from("v"),
    )
    .await
    .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_as(&pool, user).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM user_credentials WHERE user_id = $1")
        .bind(user)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn errors_never_carry_the_value() {
    let e = CredentialError::Seal(SealError::Tampered);
    assert!(!format!("{e} {e:?}").contains("value"));
}
