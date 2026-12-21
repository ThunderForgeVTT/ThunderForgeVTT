//! Spec 118 T016: the worker against a stand-in D&D Beyond on loopback,
//! with spec 048's generated fixture sheets (invented values).

use std::sync::Arc;

use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use uuid::Uuid;

use super::*;
use crate::dndbeyond::{Hub, fetch::Origin, sweep};
use crate::secret_sealer::{MbrSealer, SecretString};
use crate::test_support::db_sync;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

const FIGHTER: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/fighter-5.pdf");
const NOT_A_SHEET: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/not-a-ddb-sheet.pdf");

/// How the stand-in answers: a sheet, nothing (403), or a sheet only with
/// the right cookie (401 with a wrong one, 403 without).
#[derive(Clone)]
enum Stand {
    Sheet(&'static [u8]),
    Missing,
    Private { cookie: &'static str },
}

async fn stand_in(stand: Stand) -> Origin {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let stand = stand.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                let body: Option<&[u8]> = match stand {
                    Stand::Sheet(b) => Some(b),
                    Stand::Missing => None,
                    Stand::Private { cookie } => {
                        if head.contains(&format!("cookie: CobaltSession={cookie}")) {
                            Some(FIGHTER)
                        } else if head.contains("cookie:") {
                            let _ = sock
                                .write_all(b"HTTP/1.1 401 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                                .await;
                            return;
                        } else {
                            None
                        }
                    }
                };
                match body {
                    Some(b) => {
                        let h = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            b.len()
                        );
                        let _ = sock.write_all(h.as_bytes()).await;
                        let _ = sock.write_all(b).await;
                    }
                    None => {
                        let _ = sock
                            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Type: application/xml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    }
                }
            });
        }
    });
    Origin::test_origin(&format!("http://127.0.0.1:{port}")).unwrap()
}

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

fn sealer() -> Arc<dyn crate::secret_sealer::SecretSealer> {
    Arc::new(MbrSealer::with_key(1, [0x09; 32]))
}

struct Table {
    state: AppState,
    gm: Uuid,
    actor: Uuid,
    world: Uuid,
}

async fn table(stand: Stand) -> Table {
    flags_on();
    let origin = stand_in(stand).await;
    let mut hub = Hub::default().with_sealer(Some(sealer()));
    hub.origin = origin;
    let mut state = test_app_state();
    state.directories.systems_dir = format!("{}/../../packs/systems", env!("CARGO_MANIFEST_DIR"));
    state.dndbeyond = Arc::new(hub);
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "GM");
    let scene = insert_test_scene(&mut db, world, gm);
    let actor = insert_test_actor(&mut db, world, scene, gm);
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_actors SET is_npc = false, actor_type = 'character',
                     description = 'placeholder text'
                 WHERE id = $1",
                actor
            )
            .execute(c)
            .await
            .unwrap();
        })
    });
    Table {
        state,
        gm,
        actor,
        world,
    }
}

impl Table {
    async fn start(&self, character_id: i64) -> Uuid {
        let mut tx = self.state.pg.begin().await.unwrap();
        let id = jobs::insert(
            &mut tx,
            &jobs::NewJob {
                user_id: self.gm,
                world_id: self.world,
                actor_id: Some(self.actor),
                new_actor_label: None,
                character_id,
                sheet_owner: "someone".into(),
                assistant_connection_id: None,
                assistant_client: None,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// Claim and work this person's next job.
    async fn work(&self) {
        let job = claim_one(&self.state, Some(self.gm))
            .await
            .unwrap()
            .unwrap();
        run_job(&self.state, job).await;
    }

    async fn job(&self, id: Uuid) -> JobRow {
        let mut c = self.state.pg.acquire().await.unwrap();
        jobs::load(&mut c, id).await.unwrap().unwrap()
    }

    async fn accept(&self, id: Uuid, review: AcceptedReview) {
        let mut c = self.state.pg.acquire().await.unwrap();
        assert!(
            jobs::accept(&mut c, id, &serde_json::to_value(review).unwrap())
                .await
                .unwrap()
        );
    }
}

#[tokio::test]
async fn a_link_import_reaches_review_then_applies_as_from_dndbeyond() {
    let t = table(Stand::Sheet(FIGHTER)).await;
    let id = t.start(4242).await;
    t.work().await;
    let ready = t.job(id).await;
    assert_eq!(
        ready.state,
        jobs::READY_FOR_REVIEW,
        "{:?}",
        ready.reason_message
    );
    assert!(ready.reading.is_some());
    let hash = ready.plan_hash.clone().unwrap();
    assert!(ready.review_expires_at.is_some());

    t.accept(
        id,
        AcceptedReview {
            plan_hash: hash,
            clear_description: true,
            ..AcceptedReview::default()
        },
    )
    .await;
    t.work().await;
    let done = t.job(id).await;
    assert_eq!(done.state, jobs::DONE, "{:?}", done.reason_message);
    let import = done.import_id.unwrap();

    let mut c = t.state.pg.acquire().await.unwrap();
    let row = sqlx::query!(
        "SELECT source, dndbeyond_character_id FROM actor_imports WHERE id = $1",
        import
    )
    .fetch_one(&mut *c)
    .await
    .unwrap();
    assert_eq!(row.source, "dndbeyond");
    assert_eq!(row.dndbeyond_character_id, Some(4242));
    let actor = sqlx::query!(
        "SELECT dndbeyond_link, description FROM world_actors WHERE id = $1",
        t.actor
    )
    .fetch_one(&mut *c)
    .await
    .unwrap();
    assert_eq!(
        actor.dndbeyond_link.as_deref(),
        Some("https://www.dndbeyond.com/characters/4242")
    );
    assert_eq!(actor.description, None, "cleared on request");
    assert!(jobs::pdf_of(&mut c, id).await.unwrap().is_none());

    // Rollback restores the placeholder's description.
    drop(c);
    crate::sheet_import::rollback::roll_back_actor_impl(
        &t.state,
        &t.state.directories.systems_dir,
        t.gm,
        false,
        t.actor,
        import,
    )
    .await
    .unwrap();
    let mut c = t.state.pg.acquire().await.unwrap();
    let back = sqlx::query_scalar!(
        "SELECT description FROM world_actors WHERE id = $1",
        t.actor
    )
    .fetch_one(&mut *c)
    .await
    .unwrap();
    assert_eq!(back.as_deref(), Some("placeholder text"));
}

#[tokio::test]
async fn a_changed_plan_is_refused() {
    let t = table(Stand::Sheet(FIGHTER)).await;
    let id = t.start(5).await;
    t.work().await;
    t.accept(
        id,
        AcceptedReview {
            plan_hash: "0".repeat(64),
            ..AcceptedReview::default()
        },
    )
    .await;
    t.work().await;
    let job = t.job(id).await;
    assert_eq!(
        (job.state.as_str(), job.reason_code.as_deref()),
        (jobs::FAILED, Some("PLAN_CHANGED"))
    );
}

#[tokio::test]
async fn a_missing_character_and_a_wrong_document_fail_with_reasons() {
    let t = table(Stand::Missing).await;
    let id = t.start(1).await;
    t.work().await;
    let job = t.job(id).await;
    assert_eq!(job.state, jobs::FAILED);
    assert_eq!(job.reason_code.as_deref(), Some("NOT_FOUND"));
    // Spec 120 FR-033: the export steps lead, privacy follows.
    let message = job.reason_message.unwrap();
    assert_eq!(message, NOT_FOUND_MESSAGE);
    let steps = [
        "anvil icon",
        "What's Next",
        "Export as PDF",
        "may be private",
    ]
    .map(|step| {
        message
            .find(step)
            .unwrap_or_else(|| panic!("{step}: {message}"))
    });
    assert!(steps.windows(2).all(|pair| pair[0] < pair[1]), "{message}");
    assert!(message.starts_with("D&D Beyond hasn't made this sheet's PDF yet"));

    let t = table(Stand::Sheet(NOT_A_SHEET)).await;
    let id = t.start(2).await;
    t.work().await;
    let job = t.job(id).await;
    assert_eq!(job.state, jobs::FAILED);
    assert_eq!(job.reason_code.as_deref(), Some("SHEET_NOT_RECOGNISED"));
}

#[tokio::test]
async fn a_private_character_uses_the_session_once_and_an_expired_one_stops() {
    let t = table(Stand::Private {
        cookie: "good-cookie",
    })
    .await;
    let sealer = t.state.dndbeyond.sealer.clone().unwrap();
    crate::user_credentials::save(
        &t.state.pg,
        sealer.as_ref(),
        t.gm,
        crate::user_credentials::DNDBEYOND_SESSION,
        &SecretString::from("good-cookie"),
    )
    .await
    .unwrap();
    let id = t.start(7).await;
    t.work().await;
    let job = t.job(id).await;
    assert_eq!(
        job.state,
        jobs::READY_FOR_REVIEW,
        "{:?}",
        job.reason_message
    );
    assert!(job.used_session);

    crate::user_credentials::save(
        &t.state.pg,
        sealer.as_ref(),
        t.gm,
        crate::user_credentials::DNDBEYOND_SESSION,
        &SecretString::from("stale-cookie"),
    )
    .await
    .unwrap();
    let id = t.start(8).await;
    t.work().await;
    let job = t.job(id).await;
    assert_eq!(job.state, jobs::FAILED);
    assert_eq!(job.reason_code.as_deref(), Some("SESSION_EXPIRED"));
    assert_eq!(job.reason_message.as_deref(), Some(SESSION_EXPIRED));
    let meta = crate::user_credentials::meta(
        &t.state.pg,
        t.gm,
        crate::user_credentials::DNDBEYOND_SESSION,
    )
    .await
    .unwrap()
    .unwrap();
    assert!(meta.refused_at.is_some());

    // No retry: the next job does not send the refused session again.
    let id = t.start(9).await;
    t.work().await;
    assert_eq!(t.job(id).await.reason_code.as_deref(), Some("NOT_FOUND"));
}

#[tokio::test]
async fn the_sweep_expires_an_unanswered_review() {
    let t = table(Stand::Sheet(FIGHTER)).await;
    let id = t.start(11).await;
    t.work().await;
    let mut c = t.state.pg.acquire().await.unwrap();
    sqlx::query!(
        "UPDATE dndbeyond_import_jobs SET review_expires_at = now() - interval '1 minute' WHERE id = $1",
        id
    )
    .execute(&mut *c)
    .await
    .unwrap();
    drop(c);
    let swept = sweep::run_once(&t.state, Some(t.gm)).await.unwrap();
    assert_eq!(swept.expired, vec![id]);
    assert_eq!(t.job(id).await.state, jobs::EXPIRED);
    let _ = json!({});
}

#[path = "connection_paths_tests.rs"]
mod connection_paths;
