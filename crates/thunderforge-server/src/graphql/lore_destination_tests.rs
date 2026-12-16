//! Spec 105 US2 (T028, T030): search answers only with what the viewer may
//! see, and only the Game Master hides an entry.

use super::*;
use crate::combat::fixtures::table;
use crate::test_support::pg::{TestDb, insert_test_lore_entry, test_db};
use crate::test_support::{test_app_state, try_test_connection};

fn write(db: &mut TestDb, entry: Uuid, title: &str, content: &str, hidden: bool) {
    let (title, content) = (title.to_owned(), content.to_owned());
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_lore_entries SET title = $2, content = $3, hidden = $4 WHERE id = $1",
                entry,
                title,
                content,
                hidden,
            )
            .execute(c)
            .await
            .expect("write entry");
        })
    });
}

#[test]
fn an_excerpt_is_plain_text() {
    assert_eq!(
        plain_text("## The *Old* Road\n\nIt runs to [[Ravenhold|the keep]] and [a map](/x)."),
        "The Old Road It runs to the keep and a map."
    );
    assert_eq!(
        plain_text("See [[Ravenhold]] ![art](/a.png)"),
        "See Ravenhold"
    );
}

#[test]
fn an_excerpt_centres_on_the_first_match() {
    let text = format!("{} needle {}", "a ".repeat(200), "b ".repeat(200));
    let excerpt = excerpt_around(&text, "NEEDLE");
    assert!(excerpt.contains("needle"), "{excerpt}");
    assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
    assert!(excerpt.chars().count() <= EXCERPT_CHARS + 2);
    assert_eq!(excerpt_around("short", "x"), "short");
}

#[test]
fn a_query_cannot_widen_itself() {
    assert_eq!(ilike_pattern(" 50%_off\\ "), "%50\\%\\_off\\\\%");
}

#[tokio::test]
async fn a_player_never_finds_a_hidden_entry_or_its_words() {
    let state = test_app_state();
    // `combat::fixtures::table` is the combat area's, on a Diesel connection.
    let t = table(&mut try_test_connection().expect("connection"));
    let mut conn = test_db();
    let open = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    let secret = insert_test_lore_entry(&mut conn, t.world_id, t.gm);
    write(
        &mut conn,
        open,
        "The Lantern Inn",
        "A quiet inn by the lantern road.",
        false,
    );
    write(
        &mut conn,
        secret,
        "Duke's secret",
        "The lantern cult answers to the duke.",
        true,
    );

    let player = search_lore_impl(
        &state,
        Viewer::caller(t.player, false),
        t.world_id,
        "lantern",
    )
    .await
    .expect("search");
    assert_eq!(
        player.iter().map(|(e, _)| e.id).collect::<Vec<_>>(),
        vec![open]
    );
    assert!(player.iter().all(|(_, excerpt)| !excerpt.contains("cult")));

    let gm = search_lore_impl(&state, Viewer::caller(t.gm, false), t.world_id, "LANTERN")
        .await
        .expect("search");
    let mut ids: Vec<Uuid> = gm.iter().map(|(e, _)| e.id).collect();
    ids.sort();
    let mut both = vec![open, secret];
    both.sort();
    assert_eq!(ids, both);

    let nothing = search_lore_impl(&state, Viewer::caller(t.gm, false), t.world_id, "  ")
        .await
        .expect("search");
    assert!(nothing.is_empty());
}

#[tokio::test]
async fn only_the_game_master_hides_an_entry() {
    let state = test_app_state();
    // `combat::fixtures::table` is the combat area's, on a Diesel connection.
    let t = table(&mut try_test_connection().expect("connection"));
    let mut conn = test_db();
    let entry = insert_test_lore_entry(&mut conn, t.world_id, t.gm);

    let refused = set_lore_entry_hidden_impl(&state, t.player, false, entry, true)
        .await
        .expect_err("a player may not hide lore");
    assert_eq!(refused.message, "Lore entry not found");

    let hidden = set_lore_entry_hidden_impl(&state, t.gm, false, entry, true)
        .await
        .expect("the GM hides it");
    assert!(hidden.hidden);

    let shown = set_lore_entry_hidden_impl(&state, t.gm, false, entry, false)
        .await
        .expect("and shows it again");
    assert!(!shown.hidden);
}
