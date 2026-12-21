//! Spec 123 T006 (FR-013, SC-008): the companion's database role holds its
//! grants and nothing else.
//!
//! Each test makes a LOGIN role in `thunderforge_discord`, as an operator
//! would, connects as it, and tries things. The refused half enumerates
//! every table in the schema, so a table added later is refused unless it is
//! granted on purpose.

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use uuid::Uuid;

use crate::test_support::{own_connection, test_database_url};

/// The role migration, run again by the tests below.
const ROLE_MIGRATION: &str =
    include_str!("../../migrations/202612231000010000_discord_companion_role.up.sql");

/// What the companion may read, whole.
const READABLE: &[&str] = &[
    "discord_requests",
    "discord_posts",
    "discord_role_limits",
    "discord_companion_state",
];

/// A LOGIN role of the test's own, dropped at the end.
struct Login {
    name: String,
    pool: PgPool,
}

impl Login {
    /// A new LOGIN role, a member of `group` and nothing else.
    async fn member_of(group: &str) -> Self {
        let name = format!("tf_discord_test_{}", Uuid::new_v4().simple());
        let password = Uuid::new_v4().simple().to_string();
        let mut admin = own_connection().await.expect("an admin connection");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE ROLE {name} LOGIN PASSWORD '{password}' IN ROLE {group}"
        )))
        .execute(&mut *admin)
        .await
        .expect("make the login role");
        Self::connect(name, &password).await
    }

    /// A new LOGIN role that may not create roles and holds nothing.
    async fn plain() -> Self {
        let name = format!("tf_discord_test_{}", Uuid::new_v4().simple());
        let password = Uuid::new_v4().simple().to_string();
        let mut admin = own_connection().await.expect("an admin connection");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE ROLE {name} LOGIN NOCREATEROLE PASSWORD '{password}'"
        )))
        .execute(&mut *admin)
        .await
        .expect("make the login role");
        Self::connect(name, &password).await
    }

    async fn connect(name: String, password: &str) -> Self {
        let options: PgConnectOptions = test_database_url().parse().expect("the test URL");
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options.username(&name).password(password))
            .await
            .expect("connect as the login role");
        Self { name, pool }
    }

    async fn drop_role(self) {
        self.pool.close().await;
        let mut admin = own_connection().await.expect("an admin connection");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP ROLE IF EXISTS {}",
            self.name
        )))
        .execute(&mut *admin)
        .await
        .expect("drop the login role");
    }
}

/// Whether `sql` is refused for want of a privilege (SQLSTATE 42501).
async fn refused(pool: &PgPool, sql: &str) -> bool {
    match sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
    {
        Ok(_) => false,
        Err(sqlx::Error::Database(e)) => e.code().as_deref() == Some("42501"),
        Err(other) => panic!("`{sql}` failed for another reason: {other}"),
    }
}

async fn allowed(pool: &PgPool, sql: &str) {
    if let Err(e) = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
    {
        panic!("`{sql}` should be allowed for the companion: {e}");
    }
}

#[tokio::test]
async fn the_group_role_exists_where_tests_migrate() {
    let mut conn = own_connection().await.unwrap();
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'thunderforge_discord' AND NOT rolcanlogin)",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert!(
        exists,
        "the role migration makes a NOLOGIN thunderforge_discord"
    );
}

#[tokio::test]
async fn the_companion_may_ask_read_back_and_keep_its_state() {
    let login = Login::member_of("thunderforge_discord").await;
    let pool = &login.pool;
    let id = Uuid::now_v7();
    let interaction = format!("role-test-{}", Uuid::new_v4().simple());

    allowed(
        pool,
        &format!(
            "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
             VALUES ('{id}', '{interaction}', 'roll', '1', '2', '3', '{{\"expression\": \"d20\"}}')
             ON CONFLICT (interaction_id) DO NOTHING"
        ),
    )
    .await;
    // A retry is the same request, and still allowed.
    allowed(
        pool,
        &format!(
            "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, body)
             VALUES ('{}', '{interaction}', 'roll', '1', '{{}}')
             ON CONFLICT (interaction_id) DO NOTHING",
            Uuid::now_v7()
        ),
    )
    .await;
    let (state, outcome): (String, Option<serde_json::Value>) =
        sqlx::query_as("SELECT state, outcome FROM discord_requests WHERE interaction_id = $1")
            .bind(&interaction)
            .fetch_one(pool)
            .await
            .expect("the companion reads its request back");
    assert_eq!((state.as_str(), outcome), ("pending", None));

    for table in READABLE {
        allowed(pool, &format!("SELECT * FROM {table} LIMIT 1")).await;
    }
    allowed(pool, "SELECT world_id, guild_id, channel_id, state, post_choices FROM discord_companion_view LIMIT 1").await;
    allowed(
        pool,
        "SELECT user_id, discord_user_id FROM discord_links LIMIT 1",
    )
    .await;
    allowed(
        pool,
        "INSERT INTO discord_companion_state (id, last_seen_at) VALUES (1, now())
         ON CONFLICT (id) DO UPDATE SET last_seen_at = EXCLUDED.last_seen_at",
    )
    .await;
    allowed(
        pool,
        "UPDATE discord_companion_state SET last_seen_at = now() WHERE id = 1",
    )
    .await;
    allowed(pool, "SELECT pg_notify('discord_role_test', 'x')").await;
    allowed(pool, "LISTEN discord_outcomes").await;

    sqlx::query("DELETE FROM discord_requests WHERE interaction_id = $1")
        .bind(&interaction)
        .execute(&mut *own_connection().await.unwrap())
        .await
        .unwrap();
    login.drop_role().await;
}

#[tokio::test]
async fn the_companion_cannot_decide_or_unask() {
    let login = Login::member_of("thunderforge_discord").await;
    let pool = &login.pool;
    let id = Uuid::now_v7();

    for sql in [
        format!(
            "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, state)
             VALUES ('{id}', 'x-{id}', 'roll', '1', 'done')"
        ),
        format!(
            "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, outcome)
             VALUES ('{id}', 'x-{id}', 'roll', '1', '{{}}')"
        ),
        "UPDATE discord_requests SET state = 'done'".to_owned(),
        "DELETE FROM discord_requests".to_owned(),
        "INSERT INTO discord_posts (world_id, happening_key, kind, text) VALUES (gen_random_uuid(), 'k', 'notice', '{}')".to_owned(),
        "UPDATE discord_posts SET posted_message_id = '1'".to_owned(),
        "DELETE FROM discord_posts".to_owned(),
        "DELETE FROM discord_companion_state".to_owned(),
        "INSERT INTO discord_role_limits (world_id, role_id, grants) VALUES (gen_random_uuid(), '1', 'Player')".to_owned(),
        "SELECT display_name FROM discord_links".to_owned(),
        "SELECT * FROM discord_links".to_owned(),
        "INSERT INTO discord_links (user_id, discord_user_id) VALUES (gen_random_uuid(), '1')".to_owned(),
        "SELECT * FROM discord_registrations".to_owned(),
        "UPDATE discord_registrations SET state = 'broken'".to_owned(),
        "INSERT INTO world_events (world_id, event_code, schema_version, created_at, updated_at) VALUES (gen_random_uuid(), 1, 1, now(), now())".to_owned(),
        "UPDATE world_roll_records SET source = 'discord'".to_owned(),
    ] {
        assert!(refused(pool, &sql).await, "the companion must be refused: {sql}");
    }
    login.drop_role().await;
}

/// Every table and view in the schema, except what it is granted, refuses
/// the companion: world events, hidden rolls, accounts, memberships and any
/// table added later.
#[tokio::test]
async fn every_other_table_refuses_the_companion() {
    let login = Login::member_of("thunderforge_discord").await;
    let mut admin = own_connection().await.unwrap();
    let relations: Vec<String> = sqlx::query_scalar(
        "SELECT tablename::text FROM pg_tables WHERE schemaname = 'public'
         UNION SELECT viewname::text FROM pg_views WHERE schemaname = 'public'
         ORDER BY 1",
    )
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    for must in [
        "world_events",
        "world_roll_records",
        "users",
        "world_members",
        "discord_links",
        "discord_registrations",
        "discord_invites",
        "user_credentials",
    ] {
        assert!(
            relations.iter().any(|r| r == must),
            "`{must}` is in the schema"
        );
    }

    let mut checked = 0;
    for relation in &relations {
        if READABLE.contains(&relation.as_str()) || relation == "discord_companion_view" {
            continue;
        }
        // Two of its columns are readable, so `SELECT 1` is allowed there;
        // `*` is not (the column grants are checked exactly elsewhere).
        let what = if relation == "discord_links" {
            "*"
        } else {
            "1"
        };
        assert!(
            refused(
                &login.pool,
                &format!("SELECT {what} FROM \"{relation}\" LIMIT 1")
            )
            .await,
            "the companion can read `{relation}`; it may read only what it posts (FR-013)"
        );
        checked += 1;
    }
    assert!(
        checked > 100,
        "only {checked} relations checked: the enumeration is wrong"
    );
    login.drop_role().await;
}

/// The migration, run where the role exists already, grants the same again;
/// and run by a role that may not create roles, where the role is missing,
/// it changes nothing and does not fail.
#[tokio::test]
async fn the_role_migration_is_idempotent_and_never_fails_without_createrole() {
    let mut admin = own_connection().await.unwrap();
    sqlx::raw_sql(ROLE_MIGRATION)
        .execute(&mut *admin)
        .await
        .expect("the role migration runs again");
    let grants = |c: &'static str| {
        format!(
            "SELECT count(*) FROM information_schema.{c} WHERE grantee = 'thunderforge_discord'"
        )
    };
    let tables: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(grants("role_table_grants")))
        .fetch_one(&mut *admin)
        .await
        .unwrap();
    // SELECT on requests, posts, the view and role limits; SELECT, INSERT and
    // UPDATE on its state. Column grants (requests' INSERT, links' SELECT)
    // are not table grants.
    assert_eq!(tables, 7, "table grants after a second run");
    let columns: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text, privilege_type::text
         FROM information_schema.column_privileges
         WHERE grantee = 'thunderforge_discord' AND table_name IN ('discord_requests', 'discord_links')
           AND NOT (table_name = 'discord_requests' AND privilege_type = 'SELECT')
         ORDER BY 1, 2, 3",
    )
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    let names: Vec<String> = columns
        .iter()
        .map(|(t, c, p)| format!("{t}.{c} {p}"))
        .collect();
    assert_eq!(
        names,
        [
            "discord_links.discord_user_id SELECT",
            "discord_links.user_id SELECT",
            "discord_requests.body INSERT",
            "discord_requests.channel_id INSERT",
            "discord_requests.discord_user_id INSERT",
            "discord_requests.guild_id INSERT",
            "discord_requests.id INSERT",
            "discord_requests.interaction_id INSERT",
            "discord_requests.kind INSERT",
        ]
    );

    // The guard, under a name no cluster has: run by a role without
    // CREATEROLE it says so and returns; nothing is made.
    let missing = format!("tf_discord_guard_{}", Uuid::new_v4().simple());
    let guarded = ROLE_MIGRATION.replace("thunderforge_discord", &missing);
    let plain = Login::plain().await;
    let mut conn = plain.pool.acquire().await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(guarded.clone()))
        .execute(&mut *conn)
        .await
        .expect("without CREATEROLE the migration must not fail");
    drop(conn);
    let made: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
            .bind(&missing)
            .fetch_one(&mut *admin)
            .await
            .unwrap();
    assert!(!made, "a role that may not create roles made one");
    plain.drop_role().await;

    // And run twice by one that may, under that name, it makes the role once.
    for _ in 0..2 {
        sqlx::raw_sql(sqlx::AssertSqlSafe(guarded.clone()))
            .execute(&mut *admin)
            .await
            .expect("the migration runs twice");
    }
    sqlx::raw_sql(sqlx::AssertSqlSafe(
        include_str!("../../migrations/202612231000010000_discord_companion_role.down.sql")
            .replace("thunderforge_discord", &missing),
    ))
    .execute(&mut *admin)
    .await
    .expect("the down migration takes the guarded role away");
    let _ = admin.close().await;
}
