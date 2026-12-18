//! Spec 117 T014, T027: an edit by quotes, and its dry run.

use chrono::Utc;
use uuid::Uuid;

use super::*;
use crate::mcp::grant::McpCall;
use crate::mcp::provenance::{Kind, load};
use crate::test_support::pg::{
    TestDb, insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;

const SECRET_WORD: &str = "Quillfeather";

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

/// An entry titled `title` holding `content` as its one revision.
fn entry(db: &mut TestDb, t: &Table, title: &str, content: &str) -> (Uuid, Uuid) {
    let id = insert_test_lore_entry(db, t.world, t.gm);
    let (title, content, gm) = (title.to_owned(), content.to_owned(), t.gm);
    let revision = db.run(move |c| {
        Box::pin(async move {
            let revision = Uuid::now_v7();
            let now = Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_lore_revisions
                     (id, lore_entry_id, content_markdown, author_id, created_at)
                 VALUES ($1, $2, $3, $4, $5)",
                revision,
                id,
                content,
                gm,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("revision");
            sqlx::query!(
                "UPDATE world_lore_entries SET title = $2, content = $3, current_revision_id = $4
                 WHERE id = $1",
                id,
                title,
                content,
                revision,
            )
            .execute(&mut *c)
            .await
            .expect("entry");
            revision
        })
    });
    (id, revision)
}

fn edit(id: Uuid, base: Uuid, pairs: &[(&str, &str)], dry_run: bool) -> EditLoreEntryInput {
    EditLoreEntryInput {
        lore_entry_id: id,
        base_revision_id: base,
        replacements: pairs
            .iter()
            .map(|(a, b)| LoreReplacementInput {
                old_text: (*a).to_owned(),
                new_text: (*b).to_owned(),
            })
            .collect(),
        dry_run,
    }
}

async fn stored(id: Uuid) -> (String, Option<Uuid>, i64) {
    let mut conn = crate::db::acquire(&test_app_state().pg).await.unwrap();
    let row = sqlx::query!(
        r#"SELECT content, current_revision_id,
                  (SELECT count(*) FROM world_lore_revisions WHERE lore_entry_id = $1) AS "n!"
           FROM world_lore_entries WHERE id = $1"#,
        id
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (row.content, row.current_revision_id, row.n)
}

async fn tagged(id: Uuid) -> bool {
    let mut conn = crate::db::acquire(&test_app_state().pg).await.unwrap();
    load(&mut conn, Kind::LoreEntry, &[id])
        .await
        .unwrap()
        .contains_key(&id)
}

/// An assistant's call through a real connection of `user`'s.
fn call(db: &mut TestDb, user: Uuid) -> McpCall {
    let connection_id = db.run(move |c| {
        Box::pin(async move {
            let client = sqlx::query_scalar!(
                "INSERT INTO assistant_clients (client_id, client_name, redirect_uris, registration)
                 VALUES ($1, 'Claude', $2, 'dynamic') RETURNING id",
                format!("test-{}", Uuid::new_v4()),
                &["http://localhost/cb".to_owned()] as &[String],
            )
            .fetch_one(&mut *c)
            .await
            .unwrap();
            sqlx::query_scalar!(
                "INSERT INTO assistant_connections
                   (user_id, client_id, client_name, scopes, created_by, updated_by)
                 VALUES ($1, $2, 'Claude', $3, $1, $1) RETURNING id",
                user,
                client,
                &["lore:write".to_owned()] as &[String],
            )
            .fetch_one(&mut *c)
            .await
            .unwrap()
        })
    });
    McpCall {
        connection_id,
        user_id: user,
        client_name: "Claude".into(),
        tool: "editLoreEntry".into(),
        writes: true,
    }
}

fn code(e: &async_graphql::Error) -> String {
    e.extensions
        .as_ref()
        .and_then(|x| x.get("code"))
        .map(|c| c.to_string().trim_matches('"').to_owned())
        .unwrap_or_default()
}

#[tokio::test]
async fn an_edit_saves_one_revision_and_answers_lightly() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let (id, base) = entry(
        &mut db,
        &t,
        "Quarter",
        "Three bridges.\n\n## Trade\nWool.\n",
    );

    let done = edit_lore_entry_impl(
        &state,
        t.gm,
        false,
        edit(
            id,
            base,
            &[("Three", "Four"), ("Wool.", "Wool and salt.")],
            false,
        ),
        Some(&call(&mut db, t.gm)),
    )
    .await
    .unwrap();
    assert!(done.saved);
    assert_eq!(done.applied, 2);
    assert_ne!(done.current_revision_id, Some(base));
    let (content, current, revisions) = stored(id).await;
    assert_eq!(content, "Four bridges.\n\n## Trade\nWool and salt.\n");
    assert_eq!(current, done.current_revision_id);
    assert_eq!(revisions, 2);
    assert!(tagged(id).await, "an assistant's saved edit is marked");
}

#[tokio::test]
async fn a_refused_edit_saves_nothing_and_says_why() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let (id, base) = entry(&mut db, &t, "Quarter", "a cat and a cat\n");

    let ambiguous = edit_lore_entry_impl(
        &state,
        t.gm,
        false,
        edit(id, base, &[("a cat", "x")], false),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(code(&ambiguous), "LORE_EDIT_AMBIGUOUS");
    let missing = edit_lore_entry_impl(
        &state,
        t.gm,
        false,
        edit(id, base, &[("and", "or"), ("and", "y")], false),
        None,
    )
    .await
    .unwrap_err();
    // The first applies, the second's quote is gone: nothing is saved.
    assert_eq!(code(&missing), "LORE_EDIT_NOT_FOUND");
    assert!(
        missing.message.contains("Replacement 2"),
        "{}",
        missing.message
    );
    let stale = edit_lore_entry_impl(
        &state,
        t.gm,
        false,
        edit(id, Uuid::now_v7(), &[("and", "or")], false),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(code(&stale), "CONFLICT");
    assert!(
        stale.message.contains(&base.to_string()),
        "{}",
        stale.message
    );
    let empty = edit_lore_entry_impl(&state, t.gm, false, edit(id, base, &[], false), None)
        .await
        .unwrap_err();
    assert_eq!(code(&empty), "LORE_EDIT_EMPTY");
    // A player may read the entry but not edit it.
    assert!(
        edit_lore_entry_impl(
            &state,
            t.player,
            false,
            edit(id, base, &[("and", "or")], false),
            None
        )
        .await
        .is_err()
    );
    assert_eq!(
        stored(id).await,
        ("a cat and a cat\n".to_owned(), Some(base), 1)
    );
}

#[tokio::test]
async fn an_edit_that_changes_nothing_makes_no_revision() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let (id, base) = entry(&mut db, &t, "Same", "Same as ever.\n");
    let done = edit_lore_entry_impl(
        &state,
        t.gm,
        false,
        edit(id, base, &[("ever", "ever")], false),
        Some(&call(&mut db, t.gm)),
    )
    .await
    .unwrap();
    assert!(!done.saved);
    assert_eq!(done.diff, "");
    assert_eq!(stored(id).await.2, 1);
    assert!(!tagged(id).await);
}

#[tokio::test]
async fn an_edit_keeps_secrets_its_writer_cannot_see() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let body = format!("Open words.\n\n:::secret ab12cd\n{SECRET_WORD}.\n:::\n");
    let (id, base) = entry(&mut db, &t, "Hesk", &body);
    // The player may edit this one entry, and still not see its secret.
    let player = t.player;
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_lore_permissions (id, lore_entry_id, world_member_user_id, level)
                 VALUES ($1, $2, $3, 'Editor')",
                Uuid::now_v7(),
                id,
                player,
            )
            .execute(c)
            .await
            .expect("grant");
        })
    });
    let dry = edit_lore_entry_impl(
        &state,
        t.player,
        false,
        edit(id, base, &[("Open", "Plain")], true),
        None,
    )
    .await
    .unwrap();
    assert!(!dry.diff.contains(SECRET_WORD), "{}", dry.diff);
    edit_lore_entry_impl(
        &state,
        t.player,
        false,
        edit(id, base, &[("Open", "Plain")], false),
        None,
    )
    .await
    .unwrap();
    let (content, _, _) = stored(id).await;
    assert!(content.starts_with("Plain words."), "{content}");
    assert!(content.contains(SECRET_WORD), "{content}");
    // Quoting the unseen secret finds nothing.
    let current = stored(id).await.1.unwrap();
    let probe = edit_lore_entry_impl(
        &state,
        t.player,
        false,
        edit(id, current, &[(SECRET_WORD, "x")], true),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(code(&probe), "LORE_EDIT_NOT_FOUND");
}

#[tokio::test]
async fn a_dry_run_shows_the_change_and_leaves_no_trace() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    entry(&mut db, &t, "Mother Hesk", "");
    let (id, base) = entry(&mut db, &t, "Quarter", "Ruled by nobody.\n");

    let dry = edit_lore_entry_impl(
        &state,
        t.gm,
        false,
        edit(
            id,
            base,
            &[("nobody", "[[Mother Hesk]] and [[Nowhere Yet]]")],
            true,
        ),
        Some(&call(&mut db, t.gm)),
    )
    .await
    .unwrap();
    assert!(!dry.saved);
    assert_eq!(dry.current_revision_id, Some(base));
    assert!(
        dry.diff
            .contains("-Ruled by nobody.\n+Ruled by [[Mother Hesk]]"),
        "{}",
        dry.diff
    );
    assert_eq!(dry.added_links.len(), 2);
    let hesk = dry
        .added_links
        .iter()
        .find(|l| l.target == "Mother Hesk")
        .unwrap();
    assert_eq!(hesk.title.as_deref(), Some("Mother Hesk"));
    assert!(!hesk.broken);
    assert!(
        dry.added_links
            .iter()
            .any(|l| l.target == "Nowhere Yet" && l.broken)
    );
    assert_eq!(
        stored(id).await,
        ("Ruled by nobody.\n".to_owned(), Some(base), 1)
    );
    assert!(!tagged(id).await, "a dry run marks nothing");

    // Refused exactly as the save would be.
    let stale = edit_lore_entry_impl(
        &state,
        t.gm,
        false,
        edit(id, Uuid::now_v7(), &[("nobody", "x")], true),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(code(&stale), "CONFLICT");
}

#[tokio::test]
async fn a_paused_world_refuses_the_edit_and_its_dry_run() {
    let state = test_app_state();
    let mut db = test_db();
    let t = table(&mut db);
    let (id, base) = entry(&mut db, &t, "Quarter", "Words.\n");
    let operator = insert_test_user(&mut db);
    crate::play_pause::pause_world_pg(
        &mut state.pg.acquire().await.unwrap(),
        operator,
        t.world,
        "Paused for a test.",
        crate::play_pause::TriggerDetail::operator(),
    )
    .await
    .unwrap();
    for dry_run in [true, false] {
        let refused = edit_lore_entry_impl(
            &state,
            t.gm,
            false,
            edit(id, base, &[("Words", "More")], dry_run),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(code(&refused), "WORLD_PLAY_PAUSED");
    }
    assert_eq!(stored(id).await.2, 1);
}
