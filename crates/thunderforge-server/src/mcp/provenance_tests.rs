//! Spec 107 T044: the AI-assisted tag, its writes and event 45.

use chrono::Utc;
use uuid::Uuid;

use super::*;
use crate::schema::{content_ai_provenance, content_ai_writes, world_events, world_lore_revisions};
use crate::test_support::{
    insert_test_lore_entry, insert_test_user, insert_test_world, try_test_connection,
};
use crate::world_events::EVENT_CODE_ASSISTANT_WROTE;

fn conn() -> PgConnection {
    try_test_connection().expect("the test database")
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

fn tag(conn: &mut PgConnection, kind: Kind, id: Uuid) -> Option<ContentAiProvenance> {
    load(conn, kind, &[id]).unwrap().remove(&id)
}

#[test]
fn a_write_tags_the_content_records_its_size_and_announces_itself_as_the_person() {
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    let entry = insert_test_lore_entry(&mut conn, world, user);

    let write_id = record_assistant_write(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .unwrap();

    let row = tag(&mut conn, Kind::LoreEntry, entry).expect("tagged");
    assert_eq!(row.client_name, "Claude");
    assert_eq!(row.assisted_for, Some(user));
    assert_eq!(row.world_id, Some(world));
    let (bytes, event): (i32, Option<i64>) = content_ai_writes::table
        .find(write_id)
        .select((content_ai_writes::bytes, content_ai_writes::world_event_id))
        .first(&mut conn)
        .unwrap();
    assert_eq!(bytes, 42);
    let (code, payload, by): (i32, Option<serde_json::Value>, Uuid) = world_events::table
        .find(event.expect("an event"))
        .select((
            world_events::event_code,
            world_events::token_event,
            world_events::created_by,
        ))
        .first(&mut conn)
        .unwrap();
    assert_eq!(code, EVENT_CODE_ASSISTANT_WROTE);
    assert_eq!(by, user);
    assert_eq!(
        payload.unwrap(),
        serde_json::json!({ "kind": "lore_entry", "contentId": entry, "client": "Claude" })
    );
}

#[test]
fn a_second_client_is_the_latest_and_the_first_is_kept() {
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    let entry = insert_test_lore_entry(&mut conn, world, user);
    record_assistant_write(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .unwrap();
    record_assistant_write(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Other"),
    )
    .unwrap();
    let row = tag(&mut conn, Kind::LoreEntry, entry).unwrap();
    assert_eq!(
        (row.client_name.as_str(), row.last_client_name.as_str()),
        ("Claude", "Other")
    );
    let writes: i64 = content_ai_writes::table
        .filter(content_ai_writes::content_id.eq(entry))
        .count()
        .get_result(&mut conn)
        .unwrap();
    assert_eq!(writes, 2);
}

#[test]
fn a_collection_entry_is_tagged_without_a_world_or_an_event() {
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let entry = Uuid::new_v4();
    let id = record_assistant_write(
        &mut conn,
        &write(user, None, Kind::CollectionEntry, entry, "Claude"),
    )
    .unwrap();
    assert!(tag(&mut conn, Kind::CollectionEntry, entry).is_some());
    let event: Option<i64> = content_ai_writes::table
        .find(id)
        .select(content_ai_writes::world_event_id)
        .first(&mut conn)
        .unwrap();
    assert_eq!(event, None);
}

#[test]
fn a_person_editing_joins_the_editors_once_and_only_where_there_is_a_tag() {
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let editor = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    let tagged = insert_test_lore_entry(&mut conn, world, user);
    let plain = insert_test_lore_entry(&mut conn, world, user);
    record_assistant_write(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, tagged, "Claude"),
    )
    .unwrap();

    assert!(record_human_edit(&mut conn, Kind::LoreEntry, tagged, editor).unwrap());
    assert!(record_human_edit(&mut conn, Kind::LoreEntry, tagged, user).unwrap());
    assert!(record_human_edit(&mut conn, Kind::LoreEntry, tagged, editor).unwrap());
    assert!(!record_human_edit(&mut conn, Kind::LoreEntry, plain, editor).unwrap());

    let row = tag(&mut conn, Kind::LoreEntry, tagged).unwrap();
    assert_eq!(row.edited_by, vec![Some(editor), Some(user)]);
    assert!(row.last_human_edit_at.is_some());
    assert!(tag(&mut conn, Kind::LoreEntry, plain).is_none());
}

#[test]
fn forgetting_removes_the_tag_and_keeps_the_writes() {
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    let entry = insert_test_lore_entry(&mut conn, world, user);
    record_assistant_write(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .unwrap();
    assert_eq!(forget(&mut conn, Kind::LoreEntry, entry).unwrap(), 1);
    assert!(tag(&mut conn, Kind::LoreEntry, entry).is_none());
    let writes: i64 = content_ai_writes::table
        .filter(content_ai_writes::content_id.eq(entry))
        .count()
        .get_result(&mut conn)
        .unwrap();
    assert_eq!(writes, 1);
}

#[test]
fn a_copy_carries_the_tag() {
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    let from = Uuid::new_v4();
    let to = Uuid::new_v4();
    record_assistant_write(
        &mut conn,
        &write(user, None, Kind::CollectionEntry, from, "Claude"),
    )
    .unwrap();
    assert_eq!(
        copy_provenance(&mut conn, Kind::CollectionEntry, from, to, Some(world)).unwrap(),
        1
    );
    let row = tag(&mut conn, Kind::CollectionEntry, to).unwrap();
    assert_eq!(
        (row.client_name.as_str(), row.world_id),
        ("Claude", Some(world))
    );
}

#[test]
fn the_persons_newest_revision_since_the_call_is_the_writes() {
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    let entry = insert_test_lore_entry(&mut conn, world, user);
    let before = Utc::now().naive_utc() - chrono::Duration::minutes(10);
    let mut revision = |at: chrono::NaiveDateTime| -> Uuid {
        let id = Uuid::now_v7();
        diesel::insert_into(world_lore_revisions::table)
            .values((
                world_lore_revisions::id.eq(id),
                world_lore_revisions::lore_entry_id.eq(entry),
                world_lore_revisions::content_markdown.eq("text"),
                world_lore_revisions::author_id.eq(user),
                world_lore_revisions::created_at.eq(at),
            ))
            .execute(&mut conn)
            .unwrap();
        id
    };
    let old = revision(before);
    let new = revision(Utc::now().naive_utc());
    let write_id = record_assistant_write(
        &mut conn,
        &write(user, Some(world), Kind::LoreEntry, entry, "Claude"),
    )
    .unwrap();
    let via = |id: Uuid, conn: &mut PgConnection| -> Option<i64> {
        world_lore_revisions::table
            .find(id)
            .select(world_lore_revisions::via_assistant_write_id)
            .first(conn)
            .unwrap()
    };
    assert_eq!(via(new, &mut conn), Some(write_id));
    assert_eq!(via(old, &mut conn), None);
}

#[test]
fn every_kind_round_trips_through_its_name() {
    for kind in Kind::ALL {
        assert_eq!(Kind::parse(kind.as_str()), Some(kind));
    }
    let names: Vec<_> = Kind::ALL.iter().map(|k| k.as_str()).collect();
    // The migration's CHECK lists the same seven.
    assert_eq!(names.len(), 7);
    let _ = content_ai_provenance::table;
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

#[derive(diesel::QueryableByName)]
struct TriggerArgument {
    #[diesel(sql_type = diesel::sql_types::Text)]
    kind: String,
}

#[test]
fn every_kind_forgets_its_tag_when_its_row_goes_whatever_deletes_it() {
    let mut conn = conn();
    for kind in Kind::ALL {
        let (_, table) = KIND_TABLES
            .iter()
            .find(|(k, _)| *k == kind)
            .unwrap_or_else(|| panic!("{kind:?} has no table in KIND_TABLES"));
        // The trigger's argument, read back from the catalogue.
        let found: Vec<TriggerArgument> = diesel::sql_query(
            "SELECT encode(t.tgargs, 'escape') AS kind FROM pg_trigger t \
             JOIN pg_proc p ON p.oid = t.tgfoid \
             WHERE t.tgrelid = $1::regclass AND p.proname = 'forget_ai_provenance'",
        )
        .bind::<diesel::sql_types::Text, _>(*table)
        .load(&mut conn)
        .unwrap();
        assert!(
            found
                .iter()
                .any(|t| t.kind.trim_end_matches("\\000") == kind.as_str()),
            "{table} has no trigger forgetting `{}`",
            kind.as_str()
        );
    }
}

#[test]
fn deleting_tagged_content_takes_the_tag_and_keeps_the_write() {
    use crate::test_support::{insert_test_ability, insert_test_item};
    let mut conn = conn();
    let user = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, user);
    let cases = [
        (
            Kind::LoreEntry,
            insert_test_lore_entry(&mut conn, world, user),
            "world_lore_entries",
        ),
        (
            Kind::Item,
            insert_test_item(&mut conn, world, user),
            "world_items",
        ),
        (
            Kind::Ability,
            insert_test_ability(&mut conn, world, user),
            "world_abilities",
        ),
    ];
    for (kind, id, table) in cases {
        record_assistant_write(&mut conn, &write(user, Some(world), kind, id, "Claude")).unwrap();
        diesel::sql_query(format!("DELETE FROM {table} WHERE id = $1"))
            .bind::<diesel::sql_types::Uuid, _>(id)
            .execute(&mut conn)
            .unwrap();
        assert!(
            tag(&mut conn, kind, id).is_none(),
            "{table}: the tag stayed"
        );
        let writes: i64 = content_ai_writes::table
            .filter(content_ai_writes::content_id.eq(id))
            .count()
            .get_result(&mut conn)
            .unwrap();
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
