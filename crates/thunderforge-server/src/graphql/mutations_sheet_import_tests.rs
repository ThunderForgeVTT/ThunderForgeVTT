//! Spec 048 T035: bringing a D&D Beyond sheet onto an actor, end to end on
//! the server — preview, apply, the rules on who may, and what a refusal
//! leaves behind.
//!
//! The sheets are the generated fixtures in `packs/systems/dnd5e/sheet`,
//! with invented values. The flag is written on for every case here; the
//! flag-off refusal is asked of `require_enabled`, so no test switches the
//! instance's flag off under another.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::sheet_import::apply::{ApplyInput, apply_sheet_import_impl, read_natively};
use crate::sheet_import::preview::{require_enabled, sheet_import_preview_impl};
use crate::sheet_import::records::actor_imports_impl;
use crate::state::AppState;
use crate::storage::rustfs::{RustFsConfig, read_object};
use crate::test_support::db_sync;
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;
use thunderforge_sheet_import::plan_hash;

const FIGHTER_WIZARD: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/fighter3-wizard2.pdf");
const NOT_A_SHEET: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/not-a-ddb-sheet.pdf");

fn systems_dir() -> String {
    format!("{}/../../packs/systems", env!("CARGO_MANIFEST_DIR"))
}

fn flag_on() {
    let now = chrono::Utc::now().naive_utc();
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO instance_settings (key, value, updated_at, created_at)
                 VALUES ($1, 'true', $2, $2)
                 ON CONFLICT (key) DO UPDATE SET value = 'true'",
                crate::settings::features::SHEET_IMPORT,
                now,
            )
            .execute(c)
            .await
        })
    })
    .expect("flag written");
}

struct Table {
    state: AppState,
    gm: Uuid,
    world: Uuid,
    actor: Uuid,
}

/// A world with its GM and one claimable 5e player character.
fn table() -> Table {
    let state = test_app_state();
    flag_on();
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
                     available_for_claim = true
                 WHERE id = $1",
                actor,
            )
            .execute(c)
            .await
        })
    })
    .expect("a claimable character");
    Table {
        state,
        gm,
        world,
        actor,
    }
}

impl Table {
    fn member(&self, role: &str) -> Uuid {
        let mut db = test_db();
        let user = insert_test_user(&mut db);
        insert_test_world_member(&mut db, self.world, user, role);
        user
    }

    fn grant(&self, user: Uuid, level: &str) {
        let (actor, level) = (self.actor, level.to_string());
        let now = chrono::Utc::now().naive_utc();
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "INSERT INTO world_actor_permissions (id, actor_id, user_id, level,
                         created_at, updated_at)
                     VALUES ($1, $2, $3, $4, $5, $5)",
                    Uuid::now_v7(),
                    actor,
                    user,
                    level,
                    now,
                )
                .execute(c)
                .await
            })
        })
        .expect("permission granted");
    }

    async fn claimant(&self) -> Uuid {
        let player = self.member("Player");
        crate::graphql::mutations_actor_claims::claim_actor_impl(
            &self.state,
            player,
            self.world,
            self.actor,
        )
        .await
        .expect("the player claims the character");
        player
    }

    async fn preview(&self, user: Uuid, corrections: Option<Value>) -> Result<String, String> {
        self.plan_of(user, FIGHTER_WIZARD, corrections)
            .await
            .map(|plan| plan_hash(&plan))
    }

    /// The review `user` would see for `bytes`.
    async fn plan_of(
        &self,
        user: Uuid,
        bytes: &[u8],
        corrections: Option<Value>,
    ) -> Result<thunderforge_sheet_import::ImportPlan, String> {
        let (_, reading) = read_natively("dnd5e", bytes).expect("the fixture reads");
        sheet_import_preview_impl(
            &self.state,
            &systems_dir(),
            user,
            false,
            self.actor,
            &reading,
            corrections.as_ref(),
        )
        .await
        .map_err(|e| e.code())
    }

    async fn apply(
        &self,
        user: Uuid,
        bytes: &[u8],
        corrections: Option<Value>,
        hash: String,
    ) -> Result<crate::sheet_import::ActorImport, String> {
        apply_sheet_import_impl(
            &self.state,
            &systems_dir(),
            user,
            false,
            ApplyInput {
                actor_id: self.actor,
                bytes: bytes.to_vec(),
                corrections,
                overwrite_play_state: Vec::new(),
                plan_hash: hash,
                clear_description: false,
            },
        )
        .await
        .map_err(|e| e.code())
    }

    /// What an import writes, counted.
    fn counts(&self) -> (i64, i64, i64, i64) {
        let (actor, world) = (self.actor, self.world);
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    r#"SELECT
                         (SELECT count(*) FROM actor_imports WHERE actor_id = $1) AS "imports!",
                         (SELECT count(*) FROM world_actor_abilities WHERE actor_id = $1)
                             AS "abilities!",
                         (SELECT count(*) FROM world_actor_inventory WHERE actor_id = $1)
                             AS "items!",
                         (SELECT count(*) FROM world_staged_content WHERE world_id = $2)
                             AS "staged!""#,
                    actor,
                    world,
                )
                .fetch_one(c)
                .await
                .map(|r| (r.imports, r.abilities, r.items, r.staged))
            })
        })
        .unwrap()
    }

    fn system_data(&self) -> Option<(Option<Value>, Option<Value>)> {
        let actor = self.actor;
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "SELECT ability_data, trait_data FROM world_actor_system_data
                     WHERE actor_id = $1 LIMIT 1",
                    actor,
                )
                .fetch_optional(c)
                .await
                .map(|row| row.map(|r| (r.ability_data, r.trait_data)))
            })
        })
        .unwrap()
    }
}

#[tokio::test]
async fn the_preview_writes_nothing() {
    let t = table();
    let player = t.claimant().await;
    let before = t.counts();
    t.preview(player, None).await.expect("a plan");
    assert_eq!(t.counts(), before);
    assert_eq!(t.system_data(), None);
}

#[tokio::test]
async fn a_declined_review_uploads_nothing() {
    let t = table();
    let player = t.claimant().await;
    // Declining is not calling apply: the preview is all that ran.
    t.preview(player, None).await.expect("a plan");
    let mut conn = crate::test_support::own_connection().await.expect("conn");
    let characters = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM brought_characters WHERE owner_user_id = $1"#,
        player,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let versions = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM sheet_import_versions WHERE created_by = $1"#,
        player,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!((characters, versions), (0, 0));
}

#[tokio::test]
async fn an_apply_writes_the_sheet_links_version_record_origin_and_event() {
    let t = table();
    let player = t.claimant().await;
    let hash = t.preview(player, None).await.expect("a plan");
    let import = t
        .apply(player, FIGHTER_WIZARD, None, hash)
        .await
        .expect("applied");

    let (imports, abilities, items, staged) = t.counts();
    assert_eq!(imports, 1);
    assert!(abilities > 0, "spells and features are linked");
    assert!(items > 0, "the gear is carried");
    assert!(staged > 0, "content new to the world is staged");

    let (ability_data, _) = t.system_data().expect("system data written");
    assert!(ability_data.is_some(), "the scores land");

    let mut conn = crate::test_support::own_connection().await.expect("conn");
    let origin = sqlx::query_scalar!(
        r#"SELECT origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_actors WHERE id = $1"#,
        t.actor,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(origin, crate::compendium::origin::ContentOrigin::Uploaded);

    let row = sqlx::query!(
        "SELECT file_key, file_pages FROM sheet_import_versions WHERE id = $1",
        import.version_id.expect("an import has a version"),
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let (key, pages) = (row.file_key, row.file_pages);
    assert!(pages >= 1);
    let cfg = RustFsConfig::resolve(&t.state).await;
    assert_eq!(read_object(&cfg, &key).await.unwrap(), FIGHTER_WIZARD);

    let events: Vec<Option<Value>> = sqlx::query_scalar!(
        "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = 40",
        t.world,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        events,
        vec![Some(json!({ "actorId": t.actor, "importId": import.id }))]
    );

    let history = actor_imports_impl(&t.state, player, false, t.actor)
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].version_no, Some(1));
    assert!(history[0].file_available, "the owner may download");
}

/// Spec 048 T050 (FR-022): what the player corrected is kept apart from
/// what the server read, and the GM sees which fields they were.
#[tokio::test]
async fn a_correction_is_kept_apart_from_the_reading_and_the_gm_sees_it() {
    let t = table();
    let player = t.claimant().await;
    let corrections = json!({ "abilities.str": 15 });
    let hash = t
        .preview(player, Some(corrections.clone()))
        .await
        .expect("a plan");
    let import = t
        .apply(player, FIGHTER_WIZARD, Some(corrections.clone()), hash)
        .await
        .expect("applied");

    let (ability_data, _) = t.system_data().expect("system data written");
    assert_eq!(ability_data.unwrap()["strength"], json!(15));

    let mut conn = crate::test_support::own_connection().await.expect("conn");
    let row = sqlx::query!(
        "SELECT reading, corrections FROM sheet_import_versions WHERE id = $1",
        import.version_id.expect("a version"),
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let (reading, stored) = (row.reading, row.corrections);
    assert_eq!(stored, corrections);
    assert_eq!(reading["abilities"]["str"]["value"], json!(13), "as read");
    drop(conn);

    let history = actor_imports_impl(&t.state, t.gm, false, t.actor)
        .await
        .unwrap();
    assert_eq!(history[0].corrected, ["abilities.str"]);
}

#[tokio::test]
async fn the_gm_may_import_onto_any_actor_in_the_world() {
    let t = table();
    let hash = t.preview(t.gm, None).await.expect("a plan");
    t.apply(t.gm, FIGHTER_WIZARD, None, hash)
        .await
        .expect("applied");
    assert_eq!(t.counts().0, 1);
}

#[tokio::test]
async fn a_viewer_and_a_stranger_are_refused() {
    let t = table();
    let viewer = t.member("Player");
    t.grant(viewer, "Viewer");
    let stranger = insert_test_user(&mut test_db());
    let hash = t.preview(t.gm, None).await.expect("a plan");
    for user in [viewer, stranger] {
        assert_eq!(t.preview(user, None).await.unwrap_err(), "FORBIDDEN");
        assert_eq!(
            t.apply(user, FIGHTER_WIZARD, None, hash.clone())
                .await
                .unwrap_err(),
            "FORBIDDEN"
        );
    }
    assert_eq!(t.counts().0, 0);
    // The viewer still sees the (empty) history; the stranger does not.
    assert!(
        actor_imports_impl(&t.state, viewer, false, t.actor)
            .await
            .unwrap()
            .is_empty()
    );
    let refused = actor_imports_impl(&t.state, stranger, false, t.actor)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "FORBIDDEN");
}

#[test]
fn the_flag_off_is_refused() {
    assert_eq!(
        require_enabled(false).unwrap_err().code(),
        "FEATURE_DISABLED"
    );
}

#[tokio::test]
async fn a_changed_plan_is_refused_and_writes_nothing() {
    let t = table();
    let player = t.claimant().await;
    let before = t.counts();
    let error = t
        .apply(player, FIGHTER_WIZARD, None, "0".repeat(64))
        .await
        .unwrap_err();
    assert_eq!(error, "PLAN_CHANGED");
    assert_eq!(t.counts(), before);
    assert_eq!(t.system_data(), None);
}

const PASSWORD_PROTECTED: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/password-protected.pdf");
const TOO_MANY_PAGES: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/too-many-pages.pdf");

/// Spec 048 T047: each refusal in contracts/graphql-sheet-import.md, with
/// its code, and nothing written.
#[tokio::test]
async fn each_document_refusal_has_its_code_and_writes_nothing() {
    let t = table();
    let player = t.claimant().await;
    let before = t.counts();
    // Not a PDF at all: parsed, it would be SHEET_UNREADABLE, so the size is
    // checked before the body is.
    let oversized = vec![b'x'; thunderforge_pdf::Limits::default().max_bytes + 1];
    let cases: [(&[u8], &str); 5] = [
        (PASSWORD_PROTECTED, "SHEET_ENCRYPTED"),
        (&oversized, "SHEET_TOO_LARGE"),
        (TOO_MANY_PAGES, "SHEET_TOO_MANY_PAGES"),
        (b"not a pdf at all", "SHEET_UNREADABLE"),
        (NOT_A_SHEET, "SHEET_NOT_RECOGNISED"),
    ];
    for (bytes, code) in cases {
        let error = t
            .apply(player, bytes, None, "0".repeat(64))
            .await
            .unwrap_err();
        assert_eq!(error, code);
    }
    assert_eq!(t.counts(), before);
    assert_eq!(t.system_data(), None);
}

#[tokio::test]
async fn a_refusal_says_what_to_do_in_a_sentence() {
    let error = read_natively("dnd5e", PASSWORD_PROTECTED).unwrap_err();
    assert_eq!(error.code(), "SHEET_ENCRYPTED");
    assert!(error.message().contains("password"), "{error}");
    assert!(error.message().ends_with('.'), "{error}");
}

#[tokio::test]
async fn a_system_with_no_mapping_is_refused_and_writes_nothing() {
    let t = table();
    let player = t.claimant().await;
    sqlx::query!(
        "UPDATE world_actors SET game_system_id = 'fate_core' WHERE id = $1",
        t.actor,
    )
    .execute(&t.state.pg)
    .await
    .expect("a Fate Core character");
    let before = t.counts();
    assert_eq!(
        t.preview(player, None).await.unwrap_err(),
        "SYSTEM_HAS_NO_MAPPING"
    );
    assert_eq!(
        t.apply(player, FIGHTER_WIZARD, None, "0".repeat(64))
            .await
            .unwrap_err(),
        "SYSTEM_HAS_NO_MAPPING"
    );
    assert_eq!(t.counts(), before);
    assert_eq!(t.system_data(), None);
}

#[tokio::test]
async fn a_failed_transaction_deletes_the_stored_file() {
    let t = table();
    let player = t.claimant().await;
    let hash = t.preview(player, None).await.expect("a plan");
    let first = t
        .apply(player, FIGHTER_WIZARD, None, hash)
        .await
        .expect("the first import");

    // A correction the validator refuses fails the second import inside its
    // transaction, after the file was stored.
    let bad = json!({ "abilities.str": "a great deal" });
    let hash = t.preview(player, Some(bad.clone())).await.expect("a plan");
    let error = t
        .apply(player, FIGHTER_WIZARD, Some(bad), hash)
        .await
        .unwrap_err();
    assert_eq!(error, "VALIDATION_FAILED");
    assert_eq!(t.counts().0, 1, "only the first import is recorded");

    let character = sqlx::query_scalar!(
        "SELECT character_id FROM sheet_import_versions WHERE id = $1",
        first.version_id.unwrap(),
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap();
    let cfg = RustFsConfig::resolve(&t.state).await;
    let second = crate::sheet_import::storage::object_key(player, character, 2);
    assert!(
        read_object(&cfg, &second).await.is_err(),
        "the file is gone"
    );
    let first_key = crate::sheet_import::storage::object_key(player, character, 1);
    assert!(read_object(&cfg, &first_key).await.is_ok());
}

/// T037, FR-037: a link to staged content is withheld from every read that
/// play is composed from, not greyed out — the roll buttons and the combat
/// menu read `actorAbilities` and `actorInventory`, an attack resolves its
/// weapon through `find_weapon`, and the compendium lists world content.
#[tokio::test]
async fn a_staged_link_is_absent_from_every_play_read() {
    let t = table();
    let player = t.claimant().await;
    let hash = t.preview(player, None).await.expect("a plan");
    t.apply(player, FIGHTER_WIZARD, None, hash)
        .await
        .expect("applied");

    let staged_abilities: Vec<(Uuid, Uuid, String)> = sqlx::query!(
        r#"SELECT id, staged_id AS "staged_id!", ability_name_snapshot
           FROM world_actor_abilities WHERE actor_id = $1 AND staged_id IS NOT NULL"#,
        t.actor,
    )
    .fetch_all(&t.state.pg)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.id, r.staged_id, r.ability_name_snapshot))
    .collect();
    let staged_items: Vec<(Uuid, Uuid, String)> = sqlx::query!(
        r#"SELECT id, staged_id AS "staged_id!", item_name_snapshot
           FROM world_actor_inventory WHERE actor_id = $1 AND staged_id IS NOT NULL"#,
        t.actor,
    )
    .fetch_all(&t.state.pg)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.id, r.staged_id, r.item_name_snapshot))
    .collect();
    assert!(!staged_abilities.is_empty(), "the fixture stages spells");
    assert!(!staged_items.is_empty(), "the fixture stages gear");

    for user in [player, t.gm] {
        let delivered = crate::graphql::mutations_actor_abilities::actor_abilities_impl(
            &t.state, user, false, t.actor,
        )
        .await
        .unwrap();
        for (link, _, _) in &staged_abilities {
            assert!(delivered.iter().all(|entry| entry.id != *link));
        }
        let carried = crate::graphql::queries::inventory::actor_inventory_impl(
            &t.state,
            crate::auth::viewer::Viewer::caller(user, false),
            t.actor,
        )
        .await
        .unwrap();
        for (link, _, _) in &staged_items {
            assert!(carried.iter().all(|entry| entry.id != *link));
        }

        let world_abilities = crate::graphql::queries::ability::world_abilities_impl(
            &t.state, user, false, t.world, None,
        )
        .await
        .unwrap();
        for (_, _, name) in &staged_abilities {
            assert!(
                world_abilities.iter().all(|a| a.name != *name),
                "{name} is listed"
            );
        }
        let world_items =
            crate::graphql::queries::item::world_items_impl(&t.state, user, false, t.world, None)
                .await
                .unwrap();
        for (_, _, name) in &staged_items {
            assert!(
                world_items.iter().all(|i| i.name != *name),
                "{name} is listed"
            );
        }
    }

    // Neither the player nor the GM can swing what was never adopted.
    use crate::combat::weapon::find_weapon_pg;
    let mut conn = crate::test_support::own_connection().await.expect("conn");
    for runs_the_world in [false, true] {
        for (_, staged, _) in &staged_abilities {
            assert!(
                find_weapon_pg(
                    &mut conn,
                    t.world,
                    Some(t.actor),
                    runs_the_world,
                    Some(*staged),
                    None
                )
                .await
                .is_err()
            );
        }
        for (_, staged, _) in &staged_items {
            assert!(
                find_weapon_pg(
                    &mut conn,
                    t.world,
                    Some(t.actor),
                    runs_the_world,
                    None,
                    Some(*staged)
                )
                .await
                .is_err()
            );
        }
    }
}

#[tokio::test]
async fn the_sheet_reads_its_staged_links_and_a_stranger_does_not() {
    use crate::sheet_import::staged_links::actor_staged_links_impl;
    use crate::staged_content::StagedState;
    let t = table();
    let player = t.claimant().await;
    let hash = t.preview(player, None).await.expect("a plan");
    t.apply(player, FIGHTER_WIZARD, None, hash)
        .await
        .expect("applied");
    let staged = sqlx::query_scalar!(
        r#"SELECT (SELECT count(*) FROM world_actor_abilities
                   WHERE actor_id = $1 AND staged_id IS NOT NULL)
                + (SELECT count(*) FROM world_actor_inventory
                   WHERE actor_id = $1 AND staged_id IS NOT NULL) AS "count!""#,
        t.actor,
    )
    .fetch_one(&t.state.pg)
    .await
    .unwrap() as usize;
    for user in [player, t.gm] {
        let links = actor_staged_links_impl(&t.state, user, false, t.actor)
            .await
            .unwrap();
        assert_eq!(links.len(), staged);
        assert!(links.iter().all(|l| l.state == StagedState::Pending));
        assert!(links.iter().any(|l| l.kind == "item"));
    }
    let stranger = insert_test_user(&mut test_db());
    let refused = actor_staged_links_impl(&t.state, stranger, false, t.actor)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "FORBIDDEN");
}

#[path = "mutations_sheet_import_reimport_tests.rs"]
mod reimport;

#[path = "mutations_sheet_import_party_tests.rs"]
mod party;
