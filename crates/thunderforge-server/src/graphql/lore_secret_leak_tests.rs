//! Spec 108 (FR-028, T004): a secret block's words reach no reader who may
//! not see it, through any lore surface, and reach the Game Master
//! through every one.

use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::queries::lore::LoreQuery;
use crate::test_support::pg::{
    TestDb, insert_test_lore_entry, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::test_app_state;

const SECRET_WORD: &str = "Quillfeather";
const OPEN_WORD: &str = "Cauldronsign";

fn schema() -> Schema<LoreQuery, EmptyMutation, EmptySubscription> {
    Schema::build(LoreQuery, EmptyMutation, EmptySubscription)
        .data(test_app_state())
        .data(crate::mcp::ai_tag::loader(test_app_state()))
        .finish()
}

fn person(user_id: Uuid) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::new_v4(),
        expires_at: Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "user".to_owned(),
        disabled: false,
    }
}

const EVERY_SURFACE: &str = r#"
query($w: UUID!, $e: String!, $id: UUID!, $q: String!) {
  worldLoreEntries(worldId: $w) { id content renderedHtml }
  loreEntry(worldId: $w, slug: $e) { content renderedHtml }
  loreEntryRevisions(loreEntryId: $id) { contentMarkdown renderedHtml }
  searchLore(worldId: $w, query: $q) { entry { id content } excerpt }
}"#;

async fn read_all(world: Uuid, entry: Uuid, as_user: Uuid, query: &str) -> String {
    let response = schema()
        .execute(
            Request::new(EVERY_SURFACE)
                .variables(async_graphql::Variables::from_json(json!({
                    "w": world, "e": entry.to_string(), "id": entry, "q": query
                })))
                .data(person(as_user)),
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap().to_string()
}

#[tokio::test]
async fn a_secret_reaches_the_game_master_everywhere_and_a_player_nowhere() {
    let mut conn = test_db();
    let gm = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    insert_test_world_member(&mut conn, world, player, "Player");
    let entry = insert_test_lore_entry(&mut conn, world, gm);
    let content = format!(
        "# The Cauldron\n\nThe {OPEN_WORD} hangs crooked.\n\n:::secret ab12cd\nThe familiar is called {SECRET_WORD}.\n:::\n\n:::notice\nCredit stopped.\n:::\n"
    );
    let revision = Uuid::now_v7();
    let written = content.clone();
    conn.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_lore_revisions
                     (id, lore_entry_id, content_markdown, author_id, created_at)
                 VALUES ($1, $2, $3, $4, $5)",
                revision,
                entry,
                written,
                gm,
                Utc::now().naive_utc(),
            )
            .execute(&mut *c)
            .await
            .expect("revision");
            sqlx::query!(
                "UPDATE world_lore_entries SET content = $2, current_revision_id = $3 WHERE id = $1",
                entry,
                written,
                revision,
            )
            .execute(&mut *c)
            .await
            .expect("content");
        })
    });

    let seen_by_player = read_all(world, entry, player, OPEN_WORD).await;
    assert!(seen_by_player.contains(OPEN_WORD), "{seen_by_player}");
    assert!(!seen_by_player.contains(SECRET_WORD), "{seen_by_player}");
    assert!(!seen_by_player.contains("ab12cd"), "{seen_by_player}");
    assert!(!seen_by_player.contains("lore-secret"), "{seen_by_player}");
    assert!(
        seen_by_player.contains("lore-doc-notice"),
        "{seen_by_player}"
    );

    // Searching for the secret's own word finds nothing for the player.
    let searched = read_all(world, entry, player, SECRET_WORD).await;
    assert!(searched.contains("\"searchLore\":[]"), "{searched}");

    let seen_by_gm = read_all(world, entry, gm, SECRET_WORD).await;
    assert!(seen_by_gm.contains(SECRET_WORD), "{seen_by_gm}");
    assert!(seen_by_gm.contains("lore-secret"), "{seen_by_gm}");
    assert!(!seen_by_gm.contains("\"searchLore\":[]"), "{seen_by_gm}");
}

/// A player with a claimed character of their own.
fn player_with_character(db: &mut TestDb, world: Uuid, scene: Uuid, label: &str) -> (Uuid, Uuid) {
    let user = insert_test_user(db);
    insert_test_world_member(db, world, user, "Player");
    let label = label.to_owned();
    let actor = db.run(move |c| {
        Box::pin(async move {
            let actor = Uuid::now_v7();
            let now = Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type,
                     game_system_id, label, created_by, owned_by, is_public, is_npc,
                     created_at, updated_at)
                 VALUES ($1, $2, $3, $4, 'character', 'dnd5e', $5, $6, $6, false, false, $7, $7)",
                crate::compendium::origin::ContentOrigin::Authored
                    as crate::compendium::origin::ContentOrigin,
                actor,
                world,
                scene,
                label,
                user,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("character");
            let member = sqlx::query_scalar!(
                "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
                world,
                user,
            )
            .fetch_one(&mut *c)
            .await
            .expect("member");
            sqlx::query!(
                "INSERT INTO world_actor_claims (id, actor_id, world_member_id, claimed_at)
                 VALUES ($1, $2, $3, $4)",
                Uuid::now_v7(),
                actor,
                member,
                Utc::now(),
            )
            .execute(&mut *c)
            .await
            .expect("claim");
            actor
        })
    });
    (user, actor)
}

/// Sets an entry's title, content and hidden flag; `None` leaves one as it is.
fn set_entry(
    db: &mut TestDb,
    entry: Uuid,
    title: Option<&str>,
    content: Option<&str>,
    hidden: bool,
) {
    let (title, content) = (title.map(str::to_owned), content.map(str::to_owned));
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_lore_entries
                 SET title = COALESCE($2, title), content = COALESCE($3, content), hidden = $4
                 WHERE id = $1",
                entry,
                title,
                content,
                hidden,
            )
            .execute(c)
            .await
            .unwrap();
        })
    });
}

/// Spec 108 US4 (T038): a secret shown to one character, then to all,
/// then taken back; its words, and its links, follow exactly that.
#[tokio::test]
async fn a_secret_follows_who_it_was_shown_to_and_its_links_with_it() {
    use crate::auth::viewer::Viewer;
    use crate::graphql::backlinks::backlinks_pg;
    use crate::graphql::lore_reader::SecretSight;
    use crate::graphql::lore_secrets::*;
    use crate::markdown::links::{LinkReader, LinkTarget};

    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "Owner");
    let scene = insert_test_scene(&mut db, world, gm);
    let (wren, wren_pc) = player_with_character(&mut db, world, scene, "Wren");
    let (bram, _) = player_with_character(&mut db, world, scene, "Bram");

    let target = insert_test_lore_entry(&mut db, world, gm);
    set_entry(&mut db, target, Some("The Humming Order"), None, false);
    let entry = insert_test_lore_entry(&mut db, world, gm);
    let content = format!(
        "The {OPEN_WORD} hangs crooked.\n\n:::secret ab12cd\nThe familiar is {SECRET_WORD}, sworn to [[The Humming Order]].\n:::\n"
    );
    set_entry(
        &mut db,
        entry,
        Some("The Cracked Cauldron"),
        Some(&content),
        true,
    );
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");
    // The entry itself is shown to everyone; its secret is not.
    crate::graphql::reveals::reveal(
        &mut conn,
        world,
        gm,
        crate::auth::reveals::RevealTarget::LoreEntry,
        entry,
        &[],
    )
    .await
    .unwrap()
    .unwrap();
    crate::markdown::links::reindex_lore_entry_pg(
        &mut conn,
        world,
        entry,
        &content,
        &LinkReader::game_master(),
    )
    .await
    .unwrap();

    async fn sees(
        conn: &mut sqlx::PgConnection,
        world: Uuid,
        entry: Uuid,
        target: Uuid,
        content: &str,
        user: Uuid,
    ) -> bool {
        let viewer = Viewer::caller(user, false);
        let words = SecretSight::for_viewer_pg(conn, &viewer, world)
            .await
            .content(entry, content);
        let reader = LinkReader::for_viewer_pg(conn, viewer, world)
            .await
            .unwrap();
        let linked = !backlinks_pg(conn, world, LinkTarget::LoreEntry(target), &reader)
            .await
            .unwrap()
            .is_empty();
        assert_eq!(words.contains(SECRET_WORD), linked, "words and links agree");
        linked
    }
    let c = &content;
    let game_master = Viewer::caller(gm, false);
    assert!(sees(&mut conn, world, entry, target, c, gm).await);
    assert!(
        !sees(&mut conn, world, entry, target, c, wren).await
            && !sees(&mut conn, world, entry, target, c, bram).await
    );

    // A player may not show a secret.
    assert!(
        reveal_lore_secret_pg(
            &mut conn,
            &Viewer::caller(wren, false),
            entry,
            "ab12cd",
            &[]
        )
        .await
        .is_err()
    );
    // Nor may anyone show a secret the entry does not have.
    assert!(
        reveal_lore_secret_pg(&mut conn, &game_master, entry, "zzzzzz", &[])
            .await
            .is_err()
    );

    let shown = reveal_lore_secret_pg(&mut conn, &game_master, entry, "ab12cd", &[wren_pc])
        .await
        .unwrap();
    assert_eq!(shown.secrets[0].reveals.len(), 1);
    assert!(
        sees(&mut conn, world, entry, target, c, wren).await
            && !sees(&mut conn, world, entry, target, c, bram).await
    );

    let all = reveal_lore_secret_pg(&mut conn, &game_master, entry, "ab12cd", &[])
        .await
        .unwrap();
    assert!(sees(&mut conn, world, entry, target, c, bram).await);
    for reveal in &all.secrets[0].reveals {
        assert!(
            crate::graphql::reveals::withdraw_pg(&mut conn, world, gm, reveal.id)
                .await
                .unwrap()
        );
    }
    assert!(
        !sees(&mut conn, world, entry, target, c, wren).await
            && !sees(&mut conn, world, entry, target, c, bram).await
    );

    let record = lore_secrets_pg(&mut conn, &game_master, entry)
        .await
        .unwrap();
    let actions: Vec<&str> = record.log.iter().map(|l| l.action.as_str()).collect();
    assert_eq!(actions.iter().filter(|a| **a == "reveal").count(), 2);
    assert_eq!(actions.iter().filter(|a| **a == "withdraw").count(), 2);
    assert!(
        lore_secrets_pg(&mut conn, &Viewer::caller(wren, false), entry)
            .await
            .is_err()
    );

    // A secret shown never shows a hidden entry: only the entry's own
    // reveal does.
    let hidden = insert_test_lore_entry(&mut db, world, gm);
    set_entry(
        &mut db,
        hidden,
        None,
        Some(":::secret zz99yy\nPssst.\n:::\n"),
        true,
    );
    reveal_lore_secret_pg(&mut conn, &game_master, hidden, "zz99yy", &[])
        .await
        .unwrap();
    let visible = crate::auth::lore_visibility::is_lore_visible_pg(
        &mut conn,
        Viewer::caller(bram, false),
        hidden,
    )
    .await
    .unwrap();
    assert!(!visible, "a secret's reveal is not the entry's");
}

/// Spec 108 (FR-029): a player's note is theirs alone.
#[tokio::test]
async fn a_private_note_is_seen_by_no_one_else() {
    use crate::auth::viewer::Viewer;
    use crate::graphql::lore_secrets::*;

    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    insert_test_world_member(&mut db, world, gm, "Owner");
    let scene = insert_test_scene(&mut db, world, gm);
    let (wren, _) = player_with_character(&mut db, world, scene, "Wren");
    let (bram, _) = player_with_character(&mut db, world, scene, "Bram");
    let entry = insert_test_lore_entry(&mut db, world, gm);
    set_entry(&mut db, entry, None, None, false);
    let state = test_app_state();
    let mut conn = crate::db::acquire(&state.pg).await.expect("connection");

    let note = set_my_lore_note_pg(
        &mut conn,
        Viewer::caller(wren, false),
        entry,
        "Hesk owes us.",
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(note.body, "Hesk owes us.");
    let mine = my_lore_note_pg(&mut conn, Viewer::caller(wren, false), entry)
        .await
        .unwrap();
    assert_eq!(mine.unwrap().body, "Hesk owes us.");
    assert!(
        my_lore_note_pg(&mut conn, Viewer::caller(bram, false), entry)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        my_lore_note_pg(&mut conn, Viewer::caller(gm, false), entry)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        set_my_lore_note_pg(&mut conn, Viewer::caller(wren, false), entry, "   ")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        my_lore_note_pg(&mut conn, Viewer::caller(wren, false), entry)
            .await
            .unwrap()
            .is_none()
    );
}
