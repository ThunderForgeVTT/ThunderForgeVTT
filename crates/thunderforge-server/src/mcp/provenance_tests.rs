//! Spec 107 T044: the AI-assisted tag, its writes and event 45.

use chrono::Utc;
use uuid::Uuid;

use sqlx::PgConnection;
use sqlx::pool::PoolConnection;

use super::*;
use crate::test_support::pg::{
    insert_test_lore_entry, insert_test_user, insert_test_world, test_db,
};
use crate::test_support::test_app_state;
use crate::world_events::EVENT_CODE_ASSISTANT_WROTE;

async fn conn() -> PoolConnection<sqlx::Postgres> {
    crate::db::acquire(&test_app_state().pg)
        .await
        .expect("the test database")
}

async fn writes_of(conn: &mut PgConnection, content: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM content_ai_writes WHERE content_id = $1"#,
        content,
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

fn write<'a>(
    user: Uuid,
    world: Option<Uuid>,
    kind: Kind,
    content: Uuid,
    client: &'a str,
) -> AssistantWrite<'a> {
    AssistantWrite {
        kind,
        content_id: content,
        world_id: world,
        connection_id: None,
        user_id: user,
        client_name: client,
        tool: "createLoreEntry",
        bytes: 42,
        since: Utc::now().naive_utc() - chrono::Duration::seconds(5),
    }
}

async fn tag(conn: &mut PgConnection, kind: Kind, id: Uuid) -> Option<ContentAiProvenance> {
    load(conn, kind, &[id]).await.unwrap().remove(&id)
}

#[tokio::test]
async fn a_write_tags_the_content_records_its_size_and_announces_itself_as_the_person() {
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let entry = insert_test_lore_entry(&mut db, world, user);

    let write_id = record_assistant_write_pg(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .await
    .unwrap();

    let row = tag(&mut conn, Kind::LoreEntry, entry)
        .await
        .expect("tagged");
    assert_eq!(row.client_name, "Claude");
    assert_eq!(row.assisted_for, Some(user));
    assert_eq!(row.world_id, Some(world));
    let written = sqlx::query!(
        "SELECT bytes, world_event_id FROM content_ai_writes WHERE id = $1",
        write_id,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(written.bytes, 42);
    let event = sqlx::query!(
        "SELECT event_code, token_event, created_by FROM world_events WHERE id = $1",
        written.world_event_id.expect("an event"),
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let (code, payload, by) = (event.event_code, event.token_event, event.created_by);
    assert_eq!(code, EVENT_CODE_ASSISTANT_WROTE);
    assert_eq!(by, user);
    assert_eq!(
        payload.unwrap(),
        serde_json::json!({ "kind": "lore_entry", "contentId": entry, "client": "Claude" })
    );
}

#[tokio::test]
async fn a_second_client_is_the_latest_and_the_first_is_kept() {
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let entry = insert_test_lore_entry(&mut db, world, user);
    record_assistant_write_pg(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .await
    .unwrap();
    record_assistant_write_pg(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Other"),
    )
    .await
    .unwrap();
    let row = tag(&mut conn, Kind::LoreEntry, entry).await.unwrap();
    assert_eq!(
        (row.client_name.as_str(), row.last_client_name.as_str()),
        ("Claude", "Other")
    );
    let writes = writes_of(&mut conn, entry).await;
    assert_eq!(writes, 2);
}

#[tokio::test]
async fn a_collection_entry_is_tagged_without_a_world_or_an_event() {
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let entry = Uuid::new_v4();
    let id = record_assistant_write_pg(
        &mut conn,
        &write(user, None, Kind::CollectionEntry, entry, "Claude"),
    )
    .await
    .unwrap();
    assert!(tag(&mut conn, Kind::CollectionEntry, entry).await.is_some());
    let event = sqlx::query_scalar!(
        "SELECT world_event_id FROM content_ai_writes WHERE id = $1",
        id,
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(event, None);
}

#[tokio::test]
async fn a_person_editing_joins_the_editors_once_and_only_where_there_is_a_tag() {
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let editor = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let tagged = insert_test_lore_entry(&mut db, world, user);
    let plain = insert_test_lore_entry(&mut db, world, user);
    record_assistant_write_pg(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, tagged, "Claude"),
    )
    .await
    .unwrap();

    assert!(
        record_human_edit_pg(&mut conn, Kind::LoreEntry, tagged, editor)
            .await
            .unwrap()
    );
    assert!(
        record_human_edit_pg(&mut conn, Kind::LoreEntry, tagged, user)
            .await
            .unwrap()
    );
    assert!(
        record_human_edit_pg(&mut conn, Kind::LoreEntry, tagged, editor)
            .await
            .unwrap()
    );
    assert!(
        !record_human_edit_pg(&mut conn, Kind::LoreEntry, plain, editor)
            .await
            .unwrap()
    );

    let row = tag(&mut conn, Kind::LoreEntry, tagged).await.unwrap();
    assert_eq!(row.edited_by, vec![Some(editor), Some(user)]);
    assert!(row.last_human_edit_at.is_some());
    assert!(tag(&mut conn, Kind::LoreEntry, plain).await.is_none());
}

#[tokio::test]
async fn forgetting_removes_the_tag_and_keeps_the_writes() {
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let entry = insert_test_lore_entry(&mut db, world, user);
    record_assistant_write_pg(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .await
    .unwrap();
    assert_eq!(forget(&mut conn, Kind::LoreEntry, entry).await.unwrap(), 1);
    assert!(tag(&mut conn, Kind::LoreEntry, entry).await.is_none());
    let writes = writes_of(&mut conn, entry).await;
    assert_eq!(writes, 1);
}

#[tokio::test]
async fn a_copy_carries_the_tag() {
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let from = Uuid::new_v4();
    let to = Uuid::new_v4();
    record_assistant_write_pg(
        &mut conn,
        &write(user, None, Kind::CollectionEntry, from, "Claude"),
    )
    .await
    .unwrap();
    assert_eq!(
        copy_provenance(&mut conn, Kind::CollectionEntry, from, to, Some(world))
            .await
            .unwrap(),
        1
    );
    let row = tag(&mut conn, Kind::CollectionEntry, to).await.unwrap();
    assert_eq!(
        (row.client_name.as_str(), row.world_id),
        ("Claude", Some(world))
    );
}

#[tokio::test]
async fn the_persons_newest_revision_since_the_call_is_the_writes() {
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let entry = insert_test_lore_entry(&mut db, world, user);
    let before = Utc::now().naive_utc() - chrono::Duration::minutes(10);
    async fn revision(
        conn: &mut PgConnection,
        entry: Uuid,
        user: Uuid,
        at: chrono::NaiveDateTime,
    ) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_lore_revisions
               (id, lore_entry_id, content_markdown, author_id, created_at)
             VALUES ($1, $2, 'text', $3, $4)",
            id,
            entry,
            user,
            at,
        )
        .execute(conn)
        .await
        .unwrap();
        id
    }
    let old = revision(&mut conn, entry, user, before).await;
    let new = revision(&mut conn, entry, user, Utc::now().naive_utc()).await;
    let write_id = record_assistant_write_pg(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .await
    .unwrap();
    async fn via(conn: &mut PgConnection, id: Uuid) -> Option<i64> {
        sqlx::query_scalar!(
            "SELECT via_assistant_write_id FROM world_lore_revisions WHERE id = $1",
            id,
        )
        .fetch_one(conn)
        .await
        .unwrap()
    }
    assert_eq!(via(&mut conn, new).await, Some(write_id));
    assert_eq!(via(&mut conn, old).await, None);
}

#[test]
fn every_kind_round_trips_through_its_name() {
    for kind in Kind::ALL {
        assert_eq!(Kind::parse(kind.as_str()), Some(kind));
    }
    let names: Vec<_> = Kind::ALL.iter().map(|k| k.as_str()).collect();
    // The migration's CHECK lists the same seven.
    assert_eq!(names.len(), 7);
}

/// Each kind, the table its content lives in (T050). A kind added without
/// a table here, or a table without its trigger, fails.
const KIND_TABLES: &[(Kind, &str)] = &[
    (Kind::LoreEntry, "world_lore_entries"),
    (Kind::Actor, "world_actors"),
    (Kind::Item, "world_items"),
    (Kind::Ability, "world_abilities"),
    (Kind::CollectionEntry, "compendium_entries"),
    (Kind::Objective, "world_objectives"),
    (Kind::ObjectiveTask, "world_objective_tasks"),
];

#[tokio::test]
async fn every_kind_forgets_its_tag_when_its_row_goes_whatever_deletes_it() {
    let mut conn = conn().await;
    for kind in Kind::ALL {
        let (_, table) = KIND_TABLES
            .iter()
            .find(|(k, _)| *k == kind)
            .unwrap_or_else(|| panic!("{kind:?} has no table in KIND_TABLES"));
        // The trigger's argument, read back from the catalogue.
        let found = sqlx::query_scalar!(
            r#"SELECT encode(t.tgargs, 'escape') AS "kind!" FROM pg_trigger t
               JOIN pg_proc p ON p.oid = t.tgfoid
               WHERE t.tgrelid = $1::text::regclass AND p.proname = 'forget_ai_provenance'"#,
            *table,
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert!(
            found
                .iter()
                .any(|t| t.trim_end_matches("\\000") == kind.as_str()),
            "{table} has no trigger forgetting `{}`",
            kind.as_str()
        );
    }
}

#[tokio::test]
async fn deleting_tagged_content_takes_the_tag_and_keeps_the_write() {
    use crate::test_support::pg::{insert_test_ability, insert_test_item};
    let mut conn = conn().await;
    let mut db = test_db();
    let user = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, user);
    let cases = [
        (
            Kind::LoreEntry,
            insert_test_lore_entry(&mut db, world, user),
            "world_lore_entries",
        ),
        (
            Kind::Item,
            insert_test_item(&mut db, world, user),
            "world_items",
        ),
        (
            Kind::Ability,
            insert_test_ability(&mut db, world, user),
            "world_abilities",
        ),
    ];
    for (kind, id, table) in cases {
        record_assistant_write_pg(&mut conn, &write(user, Some(world), kind, id, "Claude"))
            .await
            .unwrap();
        // The table name is one of three this test owns, never input.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE id = $1"
        )))
        .bind(id)
        .execute(&mut *conn)
        .await
        .unwrap();
        assert!(
            tag(&mut conn, kind, id).await.is_none(),
            "{table}: the tag stayed"
        );
        let writes = writes_of(&mut conn, id).await;
        assert_eq!(writes, 1, "{table}: the write went too");
    }
}

/// A write names its content by an argument, then by the content's id in
/// the answer, then by the answer's own id. A bare `id` counts only when it
/// is the content: a planned reward's id is not its objective's.
#[test]
fn a_write_is_tagged_on_its_content_not_on_a_part_of_it() {
    let objective = Uuid::new_v4();
    let reward = Uuid::new_v4();
    let item = Uuid::new_v4();
    let args = |v: serde_json::Value| v.as_object().cloned().unwrap();

    let data = serde_json::json!({ "updatePlannedReward": { "id": objective.to_string() } });
    let sent = args(serde_json::json!({ "id": reward.to_string(), "input": {} }));
    assert_eq!(
        content_id(Kind::Objective, "updatePlannedReward", &data, &sent),
        Some(objective)
    );

    let data = serde_json::json!({ "updateObjective": { "id": objective.to_string() } });
    let sent = args(serde_json::json!({ "id": objective.to_string() }));
    assert_eq!(
        content_id(Kind::Objective, "updateObjective", &data, &sent),
        Some(objective)
    );

    let data = serde_json::json!({ "updateItemEffect": {
        "id": Uuid::new_v4().to_string(), "itemId": item.to_string(),
    }});
    let sent = args(serde_json::json!({ "effectId": Uuid::new_v4().to_string() }));
    assert_eq!(
        content_id(Kind::Item, "updateItemEffect", &data, &sent),
        Some(item)
    );
}

/// Spec 132: one call can change several actors, and each is tagged once.
#[test]
fn a_write_of_several_actors_names_them_all() {
    let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let data = serde_json::json!({ "setActorsAffiliation": [a, b] });
    let several = serde_json::json!({ "input": { "actorIds": [b, a, b] } });
    let one = serde_json::json!({ "input": { "actorId": a } });
    for (sent, expected) in [(several, vec![a, b]), (one, vec![a])] {
        let sent = sent.as_object().cloned().unwrap();
        assert_eq!(
            content_ids(Kind::Actor, "setActorsAffiliation", &data, &sent),
            expected
        );
    }
}
