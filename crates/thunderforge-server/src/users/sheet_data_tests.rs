//! An account's sheets in its export, and what deleting the account does to
//! them (spec 048 T082, T084).
//!
//! Every value is invented. The files written to storage are a few bytes of
//! made-up PDF header, not anybody's sheet.

use std::io::Read;

use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::compendium::origin::ContentOrigin;
use crate::sheet_import::{ActorImportKind, BroughtCharacter, SheetImportVersion, storage};
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

/// A character `owner` brought, with one version, and the version's key.
async fn a_sheet(conn: &mut PgConnection, owner: Uuid) -> (BroughtCharacter, SheetImportVersion) {
    let character = sqlx::query_as!(
        BroughtCharacter,
        "INSERT INTO brought_characters (owner_user_id, system_id, name, created_by, updated_by)
         VALUES ($1, 'dnd5e', 'Invented Person', $1, $1)
         RETURNING id, owner_user_id, system_id, name, created_at, updated_at, created_by,
                   updated_by",
        owner,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let key = storage::object_key(owner, character.id, 1);
    let reading = json!({ "identity.name": "Invented Person" });
    let corrections = json!({});
    let version = sqlx::query_as!(
        SheetImportVersion,
        "INSERT INTO sheet_import_versions
             (character_id, version_no, file_key, file_sha256, file_bytes, file_pages,
              reader_id, reader_version, reading, corrections, created_by, updated_by)
         VALUES ($1, 1, $2, $3, 8, 1, 'ddb-pdf', '1', $4, $5, $6, $6)
         RETURNING id, character_id, version_no, file_key, file_sha256, file_bytes,
                   file_pages, reader_id, reader_version, reading, corrections, created_at,
                   created_by, updated_by",
        character.id,
        key,
        "0".repeat(64),
        reading,
        corrections,
        owner,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (character, version)
}

fn empty_snapshot() -> Value {
    json!({ "label": "Test Actor", "systemData": {}, "abilities": [], "inventory": [] })
}

/// `by` imports `version` onto `actor`.
async fn an_import(
    conn: &mut PgConnection,
    world: Uuid,
    actor: Uuid,
    version: Uuid,
    by: Uuid,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO actor_imports
             (id, world_id, actor_id, version_id, kind, before_snapshot, written,
              created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
        id,
        world,
        actor,
        Some(version),
        ActorImportKind::Import as ActorImportKind,
        empty_snapshot(),
        json!({ "fields": ["resources.hp_max"] }),
        by,
    )
    .execute(conn)
    .await
    .unwrap();
    id
}

async fn owned_by(conn: &mut PgConnection, actor: Uuid, owner: Uuid) {
    sqlx::query!(
        "UPDATE world_actors SET owned_by = $1 WHERE id = $2",
        owner,
        actor,
    )
    .execute(conn)
    .await
    .unwrap();
}

const PDF: &[u8] = b"%PDF-1.7";

#[tokio::test]
async fn the_export_carries_the_sheets_at_v4_and_the_zip_keeps_each_file() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let scene = insert_test_scene(&mut db, world, owner);
    let actor = insert_test_actor(&mut db, world, scene, owner);
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (character, version) = a_sheet(&mut conn, owner).await;
    let import = an_import(&mut conn, world, actor, version.id, owner).await;
    drop(conn);

    let export = super::export_user_data_payload(&state, owner)
        .await
        .expect("export");

    assert_eq!(export.manifest.schema_version, "v4");
    let counts = &export.manifest.counts;
    assert_eq!(
        (
            counts.brought_characters,
            counts.sheet_versions,
            counts.actor_imports
        ),
        (1, 1, 1)
    );
    let brought = &export.brought_characters[0];
    assert_eq!(brought.id, character.id);
    assert_eq!(brought.versions.len(), 1);
    let path = super::export_content::sheet_zip_path(character.id, 1);
    assert_eq!(brought.versions[0].file, path);
    assert_eq!(brought.versions[0].reading, version.reading);
    let record = &export.actor_imports[0];
    assert_eq!((record.id, record.kind), (import, "import"));
    assert_eq!(record.version_id, Some(version.id));

    let as_json = serde_json::to_value(&export).unwrap();
    assert!(
        as_json["actor_imports"][0].get("before_snapshot").is_none(),
        "the snapshot is the server's working state, not the person's data"
    );

    let zip = super::build_zip_export(&export, &[(path.clone(), PDF.to_vec())]).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
    let mut file = archive.by_name(&path).expect("the sheet is in the ZIP");
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, PDF);
}

#[tokio::test]
async fn deleting_the_account_deletes_its_sheets_and_collects_their_files() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let scene = insert_test_scene(&mut db, world, owner);
    let actor = insert_test_actor(&mut db, world, scene, owner);
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (character, version) = a_sheet(&mut conn, owner).await;
    an_import(&mut conn, world, actor, version.id, owner).await;

    let summary = crate::users::delete_user_data_on_pg(&mut conn, owner)
        .await
        .unwrap();

    assert_eq!(summary.brought_characters_deleted, 1);
    assert_eq!(summary.sheet_file_keys, vec![version.file_key.clone()]);
    let left: (i64, i64, i64) = (
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM brought_characters WHERE id = $1"#,
            character.id,
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap(),
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM sheet_import_versions WHERE character_id = $1"#,
            character.id,
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap(),
        sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "count!" FROM actor_imports WHERE actor_id = $1"#,
            actor,
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap(),
    );
    assert_eq!(left, (0, 0, 0));
    assert!(
        serde_json::to_value(&summary)
            .unwrap()
            .get("sheet_file_keys")
            .is_none(),
        "the keys are not in the response"
    );
}

#[tokio::test]
async fn the_files_are_deleted_once_the_deletion_has_committed() {
    let state = test_app_state();
    let owner = insert_test_user(&mut test_db());
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (_, version) = a_sheet(&mut conn, owner).await;
    drop(conn);

    let cfg = crate::storage::rustfs::RustFsConfig::resolve(&state).await;
    crate::storage::rustfs::write_object(&cfg, &version.file_key, PDF.to_vec(), "application/pdf")
        .await
        .expect("write the invented sheet");
    assert!(
        crate::storage::rustfs::read_object(&cfg, &version.file_key)
            .await
            .is_ok()
    );

    let summary = super::delete_user_data_owned(&state, owner)
        .await
        .expect("deleted");

    assert_eq!(summary.users_deleted, 1);
    assert!(
        crate::storage::rustfs::read_object(&cfg, &version.file_key)
            .await
            .is_err(),
        "the file went with the account"
    );
}

#[tokio::test]
async fn a_rescued_character_keeps_its_import_records() {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let player = insert_test_user(&mut db);
    let campaign = insert_test_world(&mut db, gm);
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    sqlx::query!(
        "UPDATE worlds SET game_system_id = 'dnd5e' WHERE id = $1",
        campaign,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    let scene = insert_test_scene(&mut db, campaign, gm);
    insert_test_world_member(&mut db, campaign, player, "Player");
    let actor = insert_test_actor(&mut db, campaign, scene, gm);
    owned_by(&mut conn, actor, player).await;

    // The player brought their sheet; later the GM brought one of their own
    // onto the same character.
    let (players_character, players_version) = a_sheet(&mut conn, player).await;
    an_import(&mut conn, campaign, actor, players_version.id, player).await;
    let (_, gms_version) = a_sheet(&mut conn, gm).await;
    an_import(&mut conn, campaign, actor, gms_version.id, gm).await;

    let summary = crate::users::delete_user_data_on_pg(&mut conn, gm)
        .await
        .unwrap();
    assert_eq!(summary.sheet_file_keys, vec![gms_version.file_key]);

    let rescued = sqlx::query_scalar!(
        "SELECT a.id FROM world_actors a
         INNER JOIN worlds w ON w.id = a.world_id
         WHERE w.created_by = $1 AND a.owned_by = $1
         LIMIT 1",
        player,
    )
    .fetch_one(&mut *conn)
    .await
    .expect("the character was rescued");
    let records: Vec<(Option<Uuid>, Uuid)> = sqlx::query!(
        "SELECT version_id, created_by FROM actor_imports
         WHERE actor_id = $1
         ORDER BY applied_at ASC",
        rescued,
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.version_id, r.created_by))
    .collect();
    assert_eq!(
        records,
        vec![(Some(players_version.id), player), (None, player)],
        "both records came along; the GM's file was not kept"
    );
    let players_still = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM brought_characters WHERE id = $1"#,
        players_character.id,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(players_still, 1, "the player's own sheet is theirs");
}

#[tokio::test]
async fn what_a_co_gm_wrote_in_a_world_that_stays_passes_to_its_owner() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let co_gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let scene = insert_test_scene(&mut db, world, owner);
    insert_test_world_member(&mut db, world, co_gm, "GM");
    let npc = insert_test_actor(&mut db, world, scene, owner);
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (_, version) = a_sheet(&mut conn, co_gm).await;
    let import = an_import(&mut conn, world, npc, version.id, co_gm).await;
    let fields = json!({ "level": 1 });
    let staged = sqlx::query_scalar!(
        "INSERT INTO world_staged_content
             (world_id, player_user_id, kind, name, normalized_name, content_hash,
              field_values, origin, differs_from, first_actor_id, created_by, updated_by)
         VALUES ($1, $2, 'spell', 'Invented Bolt', 'invented bolt', $3, $4, $5, NULL, $6,
                 $2, $2)
         RETURNING id",
        world,
        co_gm,
        "b".repeat(64),
        fields,
        ContentOrigin::Uploaded as ContentOrigin,
        Some(npc),
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    sqlx::query!(
        "UPDATE world_staged_content SET decided_by = $1 WHERE id = $2",
        Some(co_gm),
        staged,
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    crate::users::delete_user_data_on_pg(&mut conn, co_gm)
        .await
        .expect("the co-GM can leave");

    let record = sqlx::query!(
        "SELECT version_id, created_by, updated_by FROM actor_imports WHERE id = $1",
        import,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        (record.version_id, record.created_by, record.updated_by),
        (None, owner, owner),
        "kept, file no longer kept"
    );
    let row = sqlx::query!(
        "SELECT player_user_id, created_by, decided_by FROM world_staged_content WHERE id = $1",
        staged,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        (row.player_user_id, row.created_by, row.decided_by),
        (owner, owner, Some(owner))
    );
}
