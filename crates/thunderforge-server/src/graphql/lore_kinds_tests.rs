//! Spec 108 US3 (T030): kinds, infoboxes, and links in fields.

use super::*;
use crate::graphql::backlinks::backlinks_sync;
use crate::markdown::links::{LinkReader, LinkTarget};
use crate::test_support::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    try_test_connection,
};

struct Table {
    gm: Uuid,
    player: Uuid,
    world: Uuid,
}

fn table(conn: &mut PgConnection) -> Table {
    let gm = insert_test_user(conn);
    let player = insert_test_user(conn);
    let world = insert_test_world(conn, gm);
    insert_test_world_member(conn, world, gm, "Owner");
    insert_test_world_member(conn, world, player, "Player");
    Table { gm, player, world }
}

fn entry(conn: &mut PgConnection, t: &Table, title: &str) -> Uuid {
    let id = insert_test_lore_entry(conn, t.world, t.gm);
    diesel::update(world_lore_entries::table.find(id))
        .set((
            world_lore_entries::title.eq(title),
            world_lore_entries::content.eq(""),
            world_lore_entries::hidden.eq(false),
        ))
        .execute(conn)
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

fn sources(conn: &mut PgConnection, t: &Table, target: Uuid, reader: &LinkReader) -> Vec<String> {
    backlinks_sync(conn, t.world, LinkTarget::LoreEntry(target), reader)
        .unwrap()
        .into_iter()
        .map(|b| b.title)
        .collect()
}

#[test]
fn built_in_kinds_hide_game_master_fields_from_players() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let for_gm = world_lore_kinds_sync(&mut conn, &gm(&t), t.world).unwrap();
    let for_player = world_lore_kinds_sync(&mut conn, &player(&t), t.world).unwrap();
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

#[test]
fn a_custom_kind_is_the_game_masters_and_unique_by_name() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let field = |label: &str, gm_only: bool| GraphQLLoreKindField {
        key: String::new(),
        label: label.to_owned(),
        gm_only,
    };
    let ship = create_lore_kind_sync(
        &mut conn,
        &gm(&t),
        t.world,
        "Ship",
        vec![field("Captain", false), field("Cargo", true)],
    )
    .unwrap();
    assert_eq!(ship.fields[0].key, "captain");
    assert!(create_lore_kind_sync(&mut conn, &gm(&t), t.world, " ship ", vec![]).is_err());
    assert!(create_lore_kind_sync(&mut conn, &gm(&t), t.world, "Person", vec![]).is_err());
    assert!(create_lore_kind_sync(&mut conn, &player(&t), t.world, "Wagon", vec![]).is_err());
    let id = Uuid::parse_str(&ship.key).unwrap();
    assert!(update_lore_kind_sync(&mut conn, &player(&t), id, Some("Boat".into()), None).is_err());
    let renamed = update_lore_kind_sync(&mut conn, &gm(&t), id, Some("Boat".into()), None).unwrap();
    assert_eq!(renamed.name, "Boat");
}

#[test]
fn links_in_fields_count_and_game_master_fields_count_only_for_the_game_master() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let hesk = entry(&mut conn, &t, "Mother Hesk");
    let guild = entry(&mut conn, &t, "The Humming Order");
    let cauldron = entry(&mut conn, &t, "The Cracked Cauldron");
    set_lore_entry_kind_sync(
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
    .unwrap();
    let gm_reader = LinkReader::game_master();
    let player_reader = LinkReader::for_viewer(&mut conn, player(&t), t.world).unwrap();
    assert_eq!(
        sources(&mut conn, &t, hesk, &player_reader),
        ["The Cracked Cauldron"]
    );
    assert_eq!(
        sources(&mut conn, &t, guild, &gm_reader),
        ["The Cracked Cauldron"]
    );
    assert!(sources(&mut conn, &t, guild, &player_reader).is_empty());
}

#[test]
fn a_player_editor_cannot_touch_a_game_master_value_and_removed_values_are_kept() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let cauldron = entry(&mut conn, &t, "The Cracked Cauldron");
    set_lore_entry_kind_sync(
        &mut conn,
        &gm(&t),
        SetLoreEntryKindInput {
            lore_entry_id: cauldron,
            kind: Some("location".into()),
            values: values(&[("region", "The Docks"), ("secrets", "A smugglers' den")]),
        },
    )
    .unwrap();
    let refused = set_lore_entry_kind_sync(
        &mut conn,
        &player(&t),
        SetLoreEntryKindInput {
            lore_entry_id: cauldron,
            kind: Some("location".into()),
            values: values(&[("secrets", "")]),
        },
    );
    assert!(refused.is_err());
    // A player's own value is merged around the Game Master's.
    let merged = set_lore_entry_kind_sync(
        &mut conn,
        &player(&t),
        SetLoreEntryKindInput {
            lore_entry_id: cauldron,
            kind: Some("location".into()),
            values: values(&[("type", "Tavern")]),
        },
    )
    .unwrap();
    assert_eq!(merged.field_values["secrets"], "A smugglers' den");
    assert_eq!(merged.field_values["type"], "Tavern");

    // A custom kind deleted: the kind goes, the values stay.
    let ship = create_lore_kind_sync(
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
    .unwrap();
    let boat = entry(&mut conn, &t, "The Gull");
    set_lore_entry_kind_sync(
        &mut conn,
        &gm(&t),
        SetLoreEntryKindInput {
            lore_entry_id: boat,
            kind: Some(ship.key.clone()),
            values: values(&[("captain", "Wren")]),
        },
    )
    .unwrap();
    let id = Uuid::parse_str(&ship.key).unwrap();
    update_lore_kind_sync(&mut conn, &gm(&t), id, None, Some(vec![])).unwrap();
    assert!(delete_lore_kind_sync(&mut conn, &player(&t), id).is_err());
    assert!(delete_lore_kind_sync(&mut conn, &gm(&t), id).unwrap());
    let (kind, kept): (Option<String>, serde_json::Value) = world_lore_entries::table
        .find(boat)
        .select((world_lore_entries::kind, world_lore_entries::field_values))
        .first(&mut conn)
        .unwrap();
    assert_eq!(kind, None);
    assert_eq!(kept["captain"], "Wren");
}
