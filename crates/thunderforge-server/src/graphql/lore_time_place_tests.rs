//! Spec 108 US5 (T047): the calendar, dates and map pins.

use super::*;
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

async fn entry(conn: &mut PgConnection, t: &Table, title: &str, hidden: bool) -> Uuid {
    let id = insert_test_lore_entry(&mut test_db(), t.world, t.gm);
    sqlx::query!(
        "UPDATE world_lore_entries SET title = $2, hidden = $3 WHERE id = $1",
        id,
        title,
        hidden
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    id
}

async fn connection() -> sqlx::pool::PoolConnection<sqlx::Postgres> {
    let state = crate::test_support::test_app_state();
    crate::db::acquire(&state.pg)
        .await
        .expect("the test database")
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

#[tokio::test]
async fn a_world_has_the_plain_calendar_until_its_game_master_sets_one() {
    let t = table(&mut test_db());
    let mut conn = connection().await;
    let plain = calendar_of(&mut conn, t.world).await.unwrap();
    assert!(plain.is_default);
    assert_eq!(plain.months.len(), 12);
    assert_eq!(plain.id, t.world);

    let gm = Viewer::caller(t.gm, false);
    assert!(
        set_cal(
            &mut conn,
            t.world,
            &Viewer::caller(t.player, false),
            vec![month("Thaw", 30)],
            vec![]
        )
        .await
        .is_err()
    );
    assert!(
        set_cal(&mut conn, t.world, &gm, vec![], vec![])
            .await
            .is_err()
    );
    assert!(
        set_cal(&mut conn, t.world, &gm, vec![month("Thaw", 101)], vec![])
            .await
            .is_err()
    );
    assert!(
        set_cal(&mut conn, t.world, &gm, vec![month("  ", 30)], vec![])
            .await
            .is_err()
    );
    assert!(
        set_cal(
            &mut conn,
            t.world,
            &gm,
            vec![month("Thaw", 30)],
            vec![era("A", 1), era("B", 1)]
        )
        .await
        .is_err()
    );
    let kept = set_cal(
        &mut conn,
        t.world,
        &gm,
        vec![month(" Thaw ", 40), month("Ember", 20)],
        vec![era("Age of Ash", 900), era("First Age", 1)],
    )
    .await
    .unwrap();
    assert!(!kept.is_default);
    assert_eq!(kept.months[0].name, "Thaw");
    assert_eq!(kept.eras[0].name, "First Age", "eras in order");
    assert_eq!(calendar_of(&mut conn, t.world).await.unwrap(), kept);
}

#[tokio::test]
async fn a_date_is_a_day_of_the_worlds_calendar_and_a_range_runs_forward() {
    let t = table(&mut test_db());
    let mut conn = connection().await;
    set_world_calendar_pg(
        &mut conn,
        &Viewer::caller(t.gm, false),
        t.world,
        CalendarInput {
            months: vec![month("Thaw", 40), month("Ember", 20)],
            eras: vec![],
        },
    )
    .await
    .unwrap();
    let siege = entry(&mut conn, &t, "The Siege of Pell", false).await;

    assert!(
        set_lore_entry_date_pg(&mut conn, siege, Some(date(1042, None, Some(3))), None)
            .await
            .is_err(),
        "day without month"
    );
    assert!(
        set_lore_entry_date_pg(&mut conn, siege, Some(date(1042, Some(3), None)), None)
            .await
            .is_err(),
        "two months a year"
    );
    assert!(
        set_lore_entry_date_pg(&mut conn, siege, Some(date(1042, Some(2), Some(21))), None)
            .await
            .is_err(),
        "Ember has 20"
    );
    assert!(
        set_lore_entry_date_pg(&mut conn, siege, None, Some(date(1042, None, None)))
            .await
            .is_err(),
        "end without start"
    );
    assert!(
        set_lore_entry_date_pg(
            &mut conn,
            siege,
            Some(date(1042, Some(2), None)),
            Some(date(1042, Some(1), Some(5)))
        )
        .await
        .is_err(),
        "end before start"
    );

    let dated = set_lore_entry_date_pg(
        &mut conn,
        siege,
        Some(date(1042, Some(1), Some(40))),
        Some(date(1043, None, None)),
    )
    .await
    .unwrap();
    let shown = GraphQLLoreEntry::from(dated);
    assert_eq!(shown.date_start, Some(date(1042, Some(1), Some(40))));
    assert_eq!(shown.date_end, Some(date(1043, None, None)));

    let cleared = GraphQLLoreEntry::from(
        set_lore_entry_date_pg(&mut conn, siege, None, None)
            .await
            .unwrap(),
    );
    assert_eq!((cleared.date_start, cleared.date_end), (None, None));
}

#[tokio::test]
async fn a_pin_is_seen_only_with_its_entry_and_stays_on_the_map() {
    let t = table(&mut test_db());
    let mut conn = connection().await;
    let tavern = entry(&mut conn, &t, "The Cracked Cauldron", false).await;
    let den = entry(&mut conn, &t, "The Smugglers' Den", true).await;

    assert!(
        set_lore_map_pin_pg(&mut conn, t.gm, tavern, 1.2, 0.5)
            .await
            .is_err()
    );
    assert!(
        set_lore_map_pin_pg(&mut conn, t.gm, tavern, f64::NAN, 0.5)
            .await
            .is_err()
    );
    set_lore_map_pin_pg(&mut conn, t.gm, tavern, 0.2, 0.2)
        .await
        .unwrap();
    set_lore_map_pin_pg(&mut conn, t.gm, tavern, 0.25, 0.75)
        .await
        .unwrap();
    set_lore_map_pin_pg(&mut conn, t.gm, den, 0.5, 0.5)
        .await
        .unwrap();

    async fn titles(conn: &mut PgConnection, world: Uuid, user: Uuid) -> Vec<(String, i32, i32)> {
        world_lore_pins_pg(conn, Viewer::caller(user, false), world)
            .await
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
    }
    assert_eq!(
        titles(&mut conn, t.world, t.gm).await,
        [
            ("The Cracked Cauldron".to_owned(), 25, 75),
            ("The Smugglers' Den".to_owned(), 50, 50)
        ],
        "one pin an entry, moved not doubled"
    );
    assert_eq!(
        titles(&mut conn, t.world, t.player).await,
        [("The Cracked Cauldron".to_owned(), 25, 75)]
    );

    assert!(remove_lore_map_pin_pg(&mut conn, tavern).await.unwrap());
    assert!(!remove_lore_map_pin_pg(&mut conn, tavern).await.unwrap());
    assert!(titles(&mut conn, t.world, t.player).await.is_empty());
}

async fn set_cal(
    conn: &mut PgConnection,
    world: Uuid,
    viewer: &Viewer,
    months: Vec<CalendarMonth>,
    eras: Vec<CalendarEra>,
) -> GraphQLResult<WorldCalendar> {
    set_world_calendar_pg(conn, viewer, world, CalendarInput { months, eras }).await
}
