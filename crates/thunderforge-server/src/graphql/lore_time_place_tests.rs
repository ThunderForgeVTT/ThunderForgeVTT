//! Spec 108 US5 (T047): the calendar, dates and map pins.

use super::*;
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

fn entry(conn: &mut PgConnection, t: &Table, title: &str, hidden: bool) -> Uuid {
    let id = insert_test_lore_entry(conn, t.world, t.gm);
    diesel::update(world_lore_entries::table.find(id))
        .set((
            world_lore_entries::title.eq(title),
            world_lore_entries::hidden.eq(hidden),
        ))
        .execute(conn)
        .unwrap();
    id
}

fn month(name: &str, days: i32) -> CalendarMonth {
    CalendarMonth {
        name: name.to_owned(),
        days,
    }
}

fn era(name: &str, start_year: i32) -> CalendarEra {
    CalendarEra {
        name: name.to_owned(),
        start_year,
    }
}

fn date(year: i32, month: Option<i32>, day: Option<i32>) -> LoreDate {
    LoreDate { year, month, day }
}

#[test]
fn a_world_has_the_plain_calendar_until_its_game_master_sets_one() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let plain = calendar_of(&mut conn, t.world).unwrap();
    assert!(plain.is_default);
    assert_eq!(plain.months.len(), 12);
    assert_eq!(plain.id, t.world);

    let gm = Viewer::caller(t.gm, false);
    let set = |conn: &mut PgConnection, viewer: &Viewer, months, eras| {
        set_world_calendar_sync(conn, viewer, t.world, CalendarInput { months, eras })
    };
    assert!(
        set(
            &mut conn,
            &Viewer::caller(t.player, false),
            vec![month("Thaw", 30)],
            vec![]
        )
        .is_err()
    );
    assert!(set(&mut conn, &gm, vec![], vec![]).is_err());
    assert!(set(&mut conn, &gm, vec![month("Thaw", 101)], vec![]).is_err());
    assert!(set(&mut conn, &gm, vec![month("  ", 30)], vec![]).is_err());
    assert!(
        set(
            &mut conn,
            &gm,
            vec![month("Thaw", 30)],
            vec![era("A", 1), era("B", 1)]
        )
        .is_err()
    );
    let kept = set(
        &mut conn,
        &gm,
        vec![month(" Thaw ", 40), month("Ember", 20)],
        vec![era("Age of Ash", 900), era("First Age", 1)],
    )
    .unwrap();
    assert!(!kept.is_default);
    assert_eq!(kept.months[0].name, "Thaw");
    assert_eq!(kept.eras[0].name, "First Age", "eras in order");
    assert_eq!(calendar_of(&mut conn, t.world).unwrap(), kept);
}

#[test]
fn a_date_is_a_day_of_the_worlds_calendar_and_a_range_runs_forward() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    set_world_calendar_sync(
        &mut conn,
        &Viewer::caller(t.gm, false),
        t.world,
        CalendarInput {
            months: vec![month("Thaw", 40), month("Ember", 20)],
            eras: vec![],
        },
    )
    .unwrap();
    let siege = entry(&mut conn, &t, "The Siege of Pell", false);
    let set = |conn: &mut PgConnection, s, e| set_lore_entry_date_sync(conn, siege, s, e);

    assert!(
        set(&mut conn, Some(date(1042, None, Some(3))), None).is_err(),
        "day without month"
    );
    assert!(
        set(&mut conn, Some(date(1042, Some(3), None)), None).is_err(),
        "two months a year"
    );
    assert!(
        set(&mut conn, Some(date(1042, Some(2), Some(21))), None).is_err(),
        "Ember has 20"
    );
    assert!(
        set(&mut conn, None, Some(date(1042, None, None))).is_err(),
        "end without start"
    );
    assert!(
        set(
            &mut conn,
            Some(date(1042, Some(2), None)),
            Some(date(1042, Some(1), Some(5)))
        )
        .is_err(),
        "end before start"
    );

    let dated = set(
        &mut conn,
        Some(date(1042, Some(1), Some(40))),
        Some(date(1043, None, None)),
    )
    .unwrap();
    let shown = GraphQLLoreEntry::from(dated);
    assert_eq!(shown.date_start, Some(date(1042, Some(1), Some(40))));
    assert_eq!(shown.date_end, Some(date(1043, None, None)));

    let cleared = GraphQLLoreEntry::from(set(&mut conn, None, None).unwrap());
    assert_eq!((cleared.date_start, cleared.date_end), (None, None));
}

#[test]
fn a_pin_is_seen_only_with_its_entry_and_stays_on_the_map() {
    let mut conn = try_test_connection().expect("the test database");
    let t = table(&mut conn);
    let tavern = entry(&mut conn, &t, "The Cracked Cauldron", false);
    let den = entry(&mut conn, &t, "The Smugglers' Den", true);

    assert!(set_lore_map_pin_sync(&mut conn, t.gm, tavern, 1.2, 0.5).is_err());
    assert!(set_lore_map_pin_sync(&mut conn, t.gm, tavern, f64::NAN, 0.5).is_err());
    set_lore_map_pin_sync(&mut conn, t.gm, tavern, 0.2, 0.2).unwrap();
    set_lore_map_pin_sync(&mut conn, t.gm, tavern, 0.25, 0.75).unwrap();
    set_lore_map_pin_sync(&mut conn, t.gm, den, 0.5, 0.5).unwrap();

    let titles = |conn: &mut PgConnection, user: Uuid| {
        world_lore_pins_sync(conn, Viewer::caller(user, false), t.world)
            .unwrap()
            .into_iter()
            .map(|p| {
                (
                    p.title,
                    (p.x * 100.0).round() as i32,
                    (p.y * 100.0).round() as i32,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        titles(&mut conn, t.gm),
        [
            ("The Cracked Cauldron".to_owned(), 25, 75),
            ("The Smugglers' Den".to_owned(), 50, 50)
        ],
        "one pin an entry, moved not doubled"
    );
    assert_eq!(
        titles(&mut conn, t.player),
        [("The Cracked Cauldron".to_owned(), 25, 75)]
    );

    assert!(remove_lore_map_pin_sync(&mut conn, tavern).unwrap());
    assert!(!remove_lore_map_pin_sync(&mut conn, tavern).unwrap());
    assert!(titles(&mut conn, t.player).is_empty());
}
