//! The rules the sheet-import tables keep themselves, whatever writes to
//! them (spec 048 data-model §2).

use super::*;
use crate::compendium::origin::ContentOrigin;
use crate::staged_content::{StagedContent, StagedState};
use crate::test_support::pg::{
    insert_test_actor, insert_test_scene, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::test_app_state;
use serde_json::json;
use sqlx::PgConnection as SqlxConnection;

async fn a_version(conn: &mut SqlxConnection, owner: Uuid) -> SheetImportVersion {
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
    let key = format!("sheets/{owner}/{}/1.pdf", character.id);
    sqlx::query_as!(
        SheetImportVersion,
        "INSERT INTO sheet_import_versions (character_id, version_no, file_key, file_sha256,
             file_bytes, file_pages, reader_id, reader_version, reading, corrections,
             created_by, updated_by)
         VALUES ($1, 1, $2, $3, 1, 1, 'ddb-pdf', '1', $4, $4, $5, $5)
         RETURNING id, character_id, version_no, file_key, file_sha256, file_bytes, file_pages,
                   reader_id, reader_version, reading, corrections, created_at, created_by,
                   updated_by",
        character.id,
        key,
        "0".repeat(64),
        json!({}),
        owner,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

/// Stage the invented piece with `origin`, returning the row.
async fn stage(
    conn: &mut SqlxConnection,
    world: Uuid,
    owner: Uuid,
    origin: ContentOrigin,
    value: &Value,
) -> Result<StagedContent, sqlx::Error> {
    sqlx::query_as!(
        StagedContent,
        r#"INSERT INTO world_staged_content (world_id, player_user_id, kind, name,
               normalized_name, content_hash, field_values, origin, differs_from,
               first_actor_id, created_by, updated_by)
           VALUES ($1, $2, 'spell', 'Invented Bolt', 'invented bolt',
                   'a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2',
                   $3, $4, NULL, NULL, $2, $2)
           RETURNING id, world_id, player_user_id, kind, name, normalized_name, content_hash,
                     field_values, origin AS "origin: ContentOrigin",
                     state AS "state: StagedState", differs_from, first_actor_id,
                     adopted_ability_id, adopted_item_id, decided_by, decided_at, created_at,
                     created_by, updated_by"#,
        world,
        owner,
        value,
        origin as ContentOrigin,
    )
    .fetch_one(&mut *conn)
    .await
}

#[tokio::test]
async fn staged_content_is_uploaded_and_starts_pending() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let fields = json!({ "level": 1 });
    let mut conn = state.pg.acquire().await.unwrap();

    let refused = stage(&mut conn, world, owner, ContentOrigin::Authored, &fields).await;
    assert!(refused.is_err(), "authored content cannot be staged");

    let row = stage(&mut conn, world, owner, ContentOrigin::Uploaded, &fields)
        .await
        .unwrap();
    assert_eq!(row.state, StagedState::Pending);

    // The same piece read twice is one row.
    let again = stage(&mut conn, world, owner, ContentOrigin::Uploaded, &fields).await;
    assert!(again.is_err());

    // Adopted names what it became; nothing else may claim to be adopted.
    let bare = sqlx::query!(
        "UPDATE world_staged_content SET state = $2 WHERE id = $1",
        row.id,
        StagedState::Adopted as StagedState,
    )
    .execute(&mut *conn)
    .await;
    assert!(bare.is_err(), "adopted with no adopted row");
}

#[tokio::test]
async fn an_import_names_its_version_and_a_rollback_what_it_restores() {
    let state = test_app_state();
    let mut db = test_db();
    let owner = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, owner);
    let scene = insert_test_scene(&mut db, world, owner);
    let actor = insert_test_actor(&mut db, world, scene, owner);
    let mut conn = state.pg.acquire().await.unwrap();
    let version = a_version(&mut conn, owner).await;
    let snapshot = json!({ "fields": {}, "links": [] });

    async fn insert(
        conn: &mut SqlxConnection,
        (world, actor, owner): (Uuid, Uuid, Uuid),
        snapshot: &Value,
        kind: ActorImportKind,
        version_id: Option<Uuid>,
        restored_from: Option<Uuid>,
    ) -> Result<ActorImport, sqlx::Error> {
        sqlx::query_as!(
            ActorImport,
            r#"INSERT INTO actor_imports (world_id, actor_id, version_id, kind, restored_from,
                   before_snapshot, written, plan_hash, created_by, updated_by)
               VALUES ($1, $2, $3, $4, $5, $6, $6, NULL, $7, $7)
               RETURNING id, world_id, actor_id, version_id, kind AS "kind: ActorImportKind",
                         restored_from, before_snapshot, written, plan_hash, applied_at,
                         created_by, updated_by"#,
            world,
            actor,
            version_id,
            kind as ActorImportKind,
            restored_from,
            snapshot,
            owner,
        )
        .fetch_one(&mut *conn)
        .await
    }
    let who = (world, actor, owner);

    let import = insert(
        &mut conn,
        who,
        &snapshot,
        ActorImportKind::Import,
        Some(version.id),
        None,
    )
    .await
    .unwrap();
    assert_eq!(import.kind, ActorImportKind::Import);

    // An import whose file is no longer kept has no version (T085): the
    // uploader's account was deleted and the foreign key cleared it.
    for (kind, version_id, restored_from) in [
        (ActorImportKind::Import, Some(version.id), Some(import.id)),
        (ActorImportKind::Rollback, None, None),
    ] {
        let refused = insert(&mut conn, who, &snapshot, kind, version_id, restored_from).await;
        assert!(
            refused.is_err(),
            "{kind:?} {version_id:?} {restored_from:?}"
        );
    }
    insert(
        &mut conn,
        who,
        &snapshot,
        ActorImportKind::Rollback,
        None,
        Some(import.id),
    )
    .await
    .expect("a rollback names the import it undoes");

    sqlx::query!(
        "DELETE FROM sheet_import_versions WHERE id = $1",
        version.id
    )
    .execute(&mut *conn)
    .await
    .expect("the version can go");
    let kept = sqlx::query_scalar!(
        "SELECT version_id FROM actor_imports WHERE id = $1",
        import.id
    )
    .fetch_one(&mut *conn)
    .await
    .expect("and the record stays");
    assert_eq!(kept, None, "file no longer kept");
}
