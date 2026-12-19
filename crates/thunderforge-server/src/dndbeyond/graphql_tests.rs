//! Spec 118 T011, T019, T031, T035: who may start, accept and follow an
//! import; the username and the session (metadata only).

use std::sync::Arc;

use secrecy::ExposeSecret as _;
use uuid::Uuid;

use super::*;
use crate::secret_sealer::MbrSealer;
use crate::test_support::db_sync;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

fn flags_on() {
    let now = chrono::Utc::now().naive_utc();
    db_sync(move |c| {
        Box::pin(async move {
            for key in [
                crate::settings::features::SHEET_IMPORT,
                crate::settings::features::DNDBEYOND_IMPORT,
            ] {
                sqlx::query!(
                    "INSERT INTO instance_settings (key, value, updated_at, created_at)
                     VALUES ($1, 'true', $2, $2)
                     ON CONFLICT (key) DO UPDATE SET value = 'true'",
                    key,
                    now,
                )
                .execute(&mut *c)
                .await
                .unwrap();
            }
        })
    });
}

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
    actor: Uuid,
}

fn table() -> Table {
    flags_on();
    let mut state = test_app_state();
    let sealer: Arc<dyn crate::secret_sealer::SecretSealer> =
        Arc::new(MbrSealer::with_key(1, [0x0a; 32]));
    state.dndbeyond = Arc::new(crate::dndbeyond::Hub::default().with_sealer(Some(sealer)));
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
        actor,
    }
}

impl Table {
    fn player(&self, claim: bool) -> Uuid {
        let mut db = test_db();
        let user = insert_test_user(&mut db);
        insert_test_world_member(&mut db, self.world, user, "Player");
        let (actor, world) = (self.actor, self.world);
        let now = chrono::Utc::now().naive_utc();
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, created_at, updated_at)
                     VALUES ($1, $2, $3, 'Editor', $4, $4)",
                    Uuid::now_v7(),
                    actor,
                    user,
                    now
                )
                .execute(&mut *c)
                .await
                .unwrap();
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
                }
            })
        });
        user
    }

    async fn username(&self, user: Uuid, name: &str) {
        sqlx::query!(
            "INSERT INTO dndbeyond_connections (user_id, username) VALUES ($1, $2)
             ON CONFLICT (user_id) DO UPDATE SET username = $2",
            user,
            name
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    async fn start(
        &self,
        user: Uuid,
        link: Option<&str>,
        assistant: bool,
    ) -> GraphQLResult<JobRow> {
        start(
            &self.state,
            user,
            false,
            assistant.then(|| (connection_of(user), "Test assistant".to_string())),
            StartDndBeyondImportInput {
                actor_id: self.actor,
                link: link.map(str::to_string),
            },
        )
        .await
    }
}

/// A real assistant connection of `user`'s: a job names it by foreign key.
fn connection_of(user: Uuid) -> Uuid {
    db_sync(move |c| {
        Box::pin(async move {
            let client: Uuid = sqlx::query_scalar(
                "INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
                 VALUES ($1, 'Test assistant', $2, 'dynamic') RETURNING id",
            )
            .bind(format!("test-{}", Uuid::new_v4()))
            .bind(vec!["http://localhost/cb".to_owned()])
            .fetch_one(&mut *c)
            .await
            .unwrap();
            sqlx::query_scalar(
                "INSERT INTO assistant_connections
                   (user_id, client_id, client_name, scopes, created_by, updated_by)
                 VALUES ($1, $2, 'Test assistant', $3, $1, $1) RETURNING id",
            )
            .bind(user)
            .bind(client)
            .bind(vec!["characters:write".to_owned()])
            .fetch_one(&mut *c)
            .await
            .unwrap()
        })
    })
}

const LINK: &str = "https://www.dndbeyond.com/characters/170033219";

#[tokio::test]
async fn a_character_link_needs_a_username_and_uses_it() {
    let t = table();
    let refused = t.start(t.gm, Some(LINK), false).await.unwrap_err();
    assert_eq!(code(&refused), "NO_USERNAME");
    t.username(t.gm, "gm_name").await;
    let job = t.start(t.gm, Some(LINK), false).await.unwrap();
    assert_eq!(
        (job.sheet_owner.as_str(), job.character_id),
        ("gm_name", 170033219)
    );
    assert_eq!(job.state, jobs::QUEUED);

    // A direct sheet link names its own owner.
    let direct = t
        .start(
            t.gm,
            Some("https://www.dndbeyond.com/sheet-pdfs/other_9.pdf"),
            false,
        )
        .await
        .unwrap();
    assert_eq!(direct.sheet_owner, "other");
}

#[tokio::test]
async fn bad_links_and_resync_without_a_link_are_refused() {
    let t = table();
    t.username(t.gm, "gm_name").await;
    let e = t
        .start(t.gm, Some("https://evil.example/x"), false)
        .await
        .unwrap_err();
    assert_eq!(code(&e), "BAD_LINK");
    let e = t.start(t.gm, None, false).await.unwrap_err();
    assert_eq!(code(&e), "NO_LINK");
    sqlx::query!(
        "UPDATE world_actors SET dndbeyond_link = $2 WHERE id = $1",
        t.actor,
        LINK
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    let resync = t.start(t.gm, None, false).await.unwrap();
    assert_eq!(resync.character_id, 170033219);
}

#[tokio::test]
async fn a_stranger_cannot_start_and_another_person_cannot_see_a_job() {
    let t = table();
    let mut db = test_db();
    let stranger = insert_test_user(&mut db);
    t.username(stranger, "s").await;
    assert!(t.start(stranger, Some(LINK), false).await.is_err());

    t.username(t.gm, "gm_name").await;
    let job = t.start(t.gm, Some(LINK), false).await.unwrap();
    assert_eq!(
        code(&own_job(&t.state, stranger, job.id).await.unwrap_err()),
        "NOT_FOUND"
    );
}

#[tokio::test]
async fn a_players_assistant_works_only_on_the_players_own_claimed_character() {
    let t = table();
    let unclaimed = t.player(false);
    t.username(unclaimed, "p1").await;
    // In the UI the player may (Editor); through an assistant, not unclaimed.
    assert!(t.start(unclaimed, Some(LINK), false).await.is_ok());
    let e = t.start(unclaimed, Some(LINK), true).await.unwrap_err();
    assert_eq!(code(&e), "NOT_ALLOWED");

    let t = table();
    let holder = t.player(true);
    t.username(holder, "p2").await;
    let job = t.start(holder, Some(LINK), true).await.unwrap();
    assert_eq!(job.assistant_client.as_deref(), Some("Test assistant"));

    // A Game Master's assistant may, on any actor in the world.
    t.username(t.gm, "gm").await;
    assert!(t.start(t.gm, Some(LINK), true).await.is_ok());
}

#[tokio::test]
async fn accepting_needs_a_waiting_review() {
    let t = table();
    t.username(t.gm, "gm").await;
    let job = t.start(t.gm, Some(LINK), false).await.unwrap();
    let e = accept(
        &t.state,
        t.gm,
        false,
        None,
        AcceptDndBeyondImportInput {
            job_id: job.id,
            plan_hash: "x".into(),
            corrections: None,
            overwrite_play_state: vec![],
            clear_description: false,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(code(&e), "NOT_READY");
}

#[tokio::test]
async fn the_connection_says_only_metadata() {
    let t = table();
    let before = connection(&t.state, t.gm).await.unwrap();
    assert!(before.username.is_none() && before.session.is_none());
    assert!(before.can_store_session);
    t.username(t.gm, "gm").await;
    let sealer = t.state.dndbeyond.sealer.clone().unwrap();
    user_credentials::save(
        &t.state.pg,
        sealer.as_ref(),
        t.gm,
        DNDBEYOND_SESSION,
        &SecretString::from("cookie-value-that-is-long-QRST"),
    )
    .await
    .unwrap();
    let after = connection(&t.state, t.gm).await.unwrap();
    let shown = format!("{after:?}");
    assert!(!shown.contains("cookie-value"), "{shown}");
    assert_eq!(after.session.unwrap().hint, "••••QRST");
}

#[test]
fn a_session_value_is_checked_without_being_echoed() {
    assert!(valid_cookie(&SecretString::from("a".repeat(40))));
    assert!(!valid_cookie(&SecretString::from("short")));
    assert!(!valid_cookie(&SecretString::from(format!(
        "{};x",
        "a".repeat(30)
    ))));
    assert!(!valid_cookie(&SecretString::from(format!(
        "{} x",
        "a".repeat(30)
    ))));
    let s = SecretString::from("abc".to_string());
    assert_eq!(s.expose_secret(), "abc");
}

#[tokio::test]
async fn the_export_names_the_username_and_a_session_but_never_its_value() {
    let t = table();
    t.username(t.gm, "gm_export").await;
    let sealer = t.state.dndbeyond.sealer.clone().unwrap();
    user_credentials::save(
        &t.state.pg,
        sealer.as_ref(),
        t.gm,
        DNDBEYOND_SESSION,
        &SecretString::from("export-secret-cookie-value-1234"),
    )
    .await
    .unwrap();
    let export = crate::users::export_user_data_payload(&t.state, t.gm)
        .await
        .unwrap();
    let text = serde_json::to_string(&export).unwrap();
    assert!(text.contains("gm_export"));
    assert!(text.contains("dndbeyond_session"));
    assert!(!text.contains("export-secret"), "the value never leaves");
    assert!(!text.contains("1234"), "nor its hint");
}

// ---------------------------------------------- spec 119: the plan tool --

const SHEET: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/wizard11-cleric1.pdf");

fn systems_dir() -> String {
    format!("{}/../../packs/systems", env!("CARGO_MANIFEST_DIR"))
}

impl Table {
    /// Move a job to review with the server's reading of the fixture, as
    /// the worker would.
    async fn ready(&self, job: Uuid) -> Value {
        let (_, reading) =
            crate::sheet_import::apply::read_natively("dnd5e", SHEET).expect("the fixture reads");
        let mut conn = crate::db::acquire(&self.state.pg).await.unwrap();
        sqlx::query!(
            "UPDATE dndbeyond_import_jobs SET state = 'parsing' WHERE id = $1",
            job
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        assert!(
            jobs::ready_for_review(
                &mut conn,
                job,
                SHEET,
                "sha",
                &reading,
                "hash",
                Utc::now() + chrono::Duration::hours(1),
            )
            .await
            .unwrap()
        );
        reading
    }

    async fn plan(
        &self,
        user: Uuid,
        assistant: bool,
        job: Uuid,
        corrections: Option<Value>,
    ) -> GraphQLResult<thunderforge_sheet_import::ImportPlan> {
        review_plan(
            &self.state,
            &systems_dir(),
            user,
            false,
            assistant,
            job,
            corrections.as_ref(),
        )
        .await
    }
}

/// FR-060: the plan tool gives the review's own plan, corrections and all.
#[tokio::test]
async fn the_plan_of_a_waiting_review_is_the_preview_s() {
    let t = table();
    t.username(t.gm, "gm").await;
    let job = t.start(t.gm, Some(LINK), false).await.unwrap();
    assert_eq!(
        code(&t.plan(t.gm, false, job.id, None).await.unwrap_err()),
        "NOT_READY"
    );
    let reading = t.ready(job.id).await;
    for corrections in [None, Some(serde_json::json!({ "abilities.str": 9 }))] {
        let plan = t
            .plan(t.gm, true, job.id, corrections.clone())
            .await
            .unwrap();
        let preview = crate::sheet_import::preview::sheet_import_preview_impl(
            &t.state,
            &systems_dir(),
            t.gm,
            false,
            t.actor,
            &reading,
            corrections.as_ref(),
        )
        .await
        .unwrap();
        assert_eq!(
            thunderforge_sheet_import::plan_hash(&plan),
            thunderforge_sheet_import::plan_hash(&preview)
        );
        assert!(!plan.content.is_empty());
    }

    let stranger = insert_test_user(&mut test_db());
    assert_eq!(
        code(&t.plan(stranger, false, job.id, None).await.unwrap_err()),
        "NOT_FOUND"
    );
}

/// FR-061a: a player's assistant reads only the plan for the player's own
/// claimed character.
#[tokio::test]
async fn a_players_assistant_reads_only_its_own_character_s_plan() {
    let t = table();
    let unclaimed = t.player(false);
    t.username(unclaimed, "p1").await;
    let job = t.start(unclaimed, Some(LINK), false).await.unwrap();
    t.ready(job.id).await;
    // In the UI the player may (Editor); through an assistant, not unclaimed.
    assert!(t.plan(unclaimed, false, job.id, None).await.is_ok());
    assert_eq!(
        code(&t.plan(unclaimed, true, job.id, None).await.unwrap_err()),
        "NOT_ALLOWED"
    );

    let t = table();
    let holder = t.player(true);
    t.username(holder, "p2").await;
    let job = t.start(holder, Some(LINK), true).await.unwrap();
    t.ready(job.id).await;
    assert!(t.plan(holder, true, job.id, None).await.is_ok());
}
