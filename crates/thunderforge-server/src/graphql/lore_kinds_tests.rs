//! Spec 108 US3 (T030): kinds, infoboxes, and links in fields.

use super::*;
use crate::graphql::backlinks::backlinks_pg;
use crate::markdown::links::{LinkReader, LinkTarget};
use crate::test_support::pg::{
    TestDb, insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};

struct Table {
    gm: Uuid,
    player: Uuid,
    world: Uuid,
}

fn table(db: &mut TestDb) -> Table {
    let gm = insert_test_user(db);
    let player = insert_test_user(db);
    let world = insert_test_world(db, gm);
    insert_test_world_member(db, world, gm, "Owner");
    insert_test_world_member(db, world, player, "Player");
    Table { gm, player, world }
}

async fn entry(conn: &mut PgConnection, t: &Table, title: &str) -> Uuid {
    let id = insert_test_lore_entry(&mut test_db(), t.world, t.gm);
    sqlx::query!(
        "UPDATE world_lore_entries SET title = $2, content = '', hidden = false WHERE id = $1",
        id,
        title
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    id
}

fn gm(t: &Table) -> Viewer {
    Viewer::caller(t.gm, false)
}

fn player(t: &Table) -> Viewer {
    Viewer::caller(t.player, false)
}

fn values(pairs: &[(&str, &str)]) -> Vec<LoreFieldValueInput> {
    pairs
        .iter()
        .map(|(k, v)| LoreFieldValueInput {
            key: (*k).to_owned(),
            value: (*v).to_owned(),
        })
        .collect()
}

async fn sources(
    conn: &mut PgConnection,
    t: &Table,
    target: Uuid,
    reader: &LinkReader,
) -> Vec<String> {
    backlinks_pg(conn, t.world, LinkTarget::LoreEntry(target), reader)
        .await
        .unwrap()
        .into_iter()
        .map(|b| b.title)
        .collect()
}

#[tokio::test]
async fn built_in_kinds_hide_game_master_fields_from_players() {
    let t = table(&mut test_db());
    let state = crate::test_support::test_app_state();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .expect("the test database");
    let for_gm = world_lore_kinds_pg(&mut conn, &gm(&t), t.world)
        .await
        .unwrap();
    let for_player = world_lore_kinds_pg(&mut conn, &player(&t), t.world)
        .await
        .unwrap();
    let names: Vec<&str> = for_gm.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(names, ["Location", "Person", "Faction", "Item", "Event"]);
    let person = |kinds: &[GraphQLLoreKind]| {
        kinds
            .iter()
            .find(|k| k.key == "person")
            .unwrap()
            .fields
            .iter()
            .map(|f| f.key.clone())
            .collect::<Vec<_>>()
    };
    assert!(person(&for_gm).contains(&"motive".to_owned()));
    assert!(!person(&for_player).contains(&"motive".to_owned()));
}

#[tokio::test]
async fn a_custom_kind_is_the_game_masters_and_unique_by_name() {
    let t = table(&mut test_db());
    let state = crate::test_support::test_app_state();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .expect("the test database");
    let field = |label: &str, gm_only: bool| GraphQLLoreKindField {
        key: String::new(),
        label: label.to_owned(),
        gm_only,
    };
    let ship = create_lore_kind_pg(
        &mut conn,
        &gm(&t),
        t.world,
        "Ship",
        vec![field("Captain", false), field("Cargo", true)],
    )
    .await
    .unwrap();
    assert_eq!(ship.fields[0].key, "captain");
    assert!(
        create_lore_kind_pg(&mut conn, &gm(&t), t.world, " ship ", vec![])
            .await
            .is_err()
    );
    assert!(
        create_lore_kind_pg(&mut conn, &gm(&t), t.world, "Person", vec![])
            .await
            .is_err()
    );
    assert!(
        create_lore_kind_pg(&mut conn, &player(&t), t.world, "Wagon", vec![])
            .await
            .is_err()
    );
    let id = Uuid::parse_str(&ship.key).unwrap();
    assert!(
        update_lore_kind_pg(&mut conn, &player(&t), id, Some("Boat".into()), None)
            .await
            .is_err()
    );
    let renamed = update_lore_kind_pg(&mut conn, &gm(&t), id, Some("Boat".into()), None)
        .await
        .unwrap();
    assert_eq!(renamed.name, "Boat");
}

#[tokio::test]
async fn links_in_fields_count_and_game_master_fields_count_only_for_the_game_master() {
    let t = table(&mut test_db());
    let state = crate::test_support::test_app_state();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .expect("the test database");
    let hesk = entry(&mut conn, &t, "Mother Hesk").await;
    let guild = entry(&mut conn, &t, "The Humming Order").await;
    let cauldron = entry(&mut conn, &t, "The Cracked Cauldron").await;
    set_lore_entry_kind_pg(
        &mut conn,
        &gm(&t),
        SetLoreEntryKindInput {
            lore_entry_id: cauldron,
            kind: Some("location".into()),
            values: values(&[
                ("ruler", "[[Mother Hesk]]"),
                ("secrets", "Owned by [[The Humming Order]]"),
            ]),
        },
    )
    .await
    .unwrap();
    let gm_reader = LinkReader::game_master();
    let player_reader = LinkReader::for_viewer_pg(&mut conn, player(&t), t.world)
        .await
        .unwrap();
    assert_eq!(
        sources(&mut conn, &t, hesk, &player_reader).await,
        ["The Cracked Cauldron"]
    );
    assert_eq!(
        sources(&mut conn, &t, guild, &gm_reader).await,
        ["The Cracked Cauldron"]
    );
    assert!(
        sources(&mut conn, &t, guild, &player_reader)
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn a_player_editor_cannot_touch_a_game_master_value_and_removed_values_are_kept() {
    let t = table(&mut test_db());
    let state = crate::test_support::test_app_state();
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .expect("the test database");
    let cauldron = entry(&mut conn, &t, "The Cracked Cauldron").await;
    set_lore_entry_kind_pg(
        &mut conn,
        &gm(&t),
        SetLoreEntryKindInput {
            lore_entry_id: cauldron,
            kind: Some("location".into()),
            values: values(&[("region", "The Docks"), ("secrets", "A smugglers' den")]),
        },
    )
    .await
    .unwrap();
    let refused = set_lore_entry_kind_pg(
        &mut conn,
        &player(&t),
        SetLoreEntryKindInput {
            lore_entry_id: cauldron,
            kind: Some("location".into()),
            values: values(&[("secrets", "")]),
        },
    )
    .await;
    assert!(refused.is_err());
    // A player's own value is merged around the Game Master's.
    let merged = set_lore_entry_kind_pg(
        &mut conn,
        &player(&t),
        SetLoreEntryKindInput {
            lore_entry_id: cauldron,
            kind: Some("location".into()),
            values: values(&[("type", "Tavern")]),
        },
    )
    .await
    .unwrap();
    assert_eq!(merged.field_values["secrets"], "A smugglers' den");
    assert_eq!(merged.field_values["type"], "Tavern");

    // A custom kind deleted: the kind goes, the values stay.
    let ship = create_lore_kind_pg(
        &mut conn,
        &gm(&t),
        t.world,
        "Ship",
        vec![GraphQLLoreKindField {
            key: String::new(),
            label: "Captain".into(),
            gm_only: false,
        }],
    )
    .await
    .unwrap();
    let boat = entry(&mut conn, &t, "The Gull").await;
    set_lore_entry_kind_pg(
        &mut conn,
        &gm(&t),
        SetLoreEntryKindInput {
            lore_entry_id: boat,
            kind: Some(ship.key.clone()),
            values: values(&[("captain", "Wren")]),
        },
    )
    .await
    .unwrap();
    let id = Uuid::parse_str(&ship.key).unwrap();
    update_lore_kind_pg(&mut conn, &gm(&t), id, None, Some(vec![]))
        .await
        .unwrap();
    assert!(
        delete_lore_kind_pg(&mut conn, &player(&t), id)
            .await
            .is_err()
    );
    assert!(delete_lore_kind_pg(&mut conn, &gm(&t), id).await.unwrap());
    let row = sqlx::query!(
        "SELECT kind, field_values FROM world_lore_entries WHERE id = $1",
        boat
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(row.kind, None);
    assert_eq!(row.field_values["captain"], "Wren");
}
