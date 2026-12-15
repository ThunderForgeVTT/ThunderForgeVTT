//! Spec 108 (FR-028, T004): a secret block's words reach no reader who may
//! not see it, through any lore surface, and reach the Game Master
//! through every one.

use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
use chrono::Utc;
use diesel::prelude::*;
use serde_json::json;
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::queries::lore::LoreQuery;
use crate::schema::{world_lore_entries, world_lore_revisions};
use crate::test_support::{
    insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_app_state, try_test_connection,
};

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
    let mut conn = try_test_connection().expect("the test database");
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
    diesel::insert_into(world_lore_revisions::table)
        .values((
            world_lore_revisions::id.eq(revision),
            world_lore_revisions::lore_entry_id.eq(entry),
            world_lore_revisions::content_markdown.eq(&content),
            world_lore_revisions::author_id.eq(gm),
            world_lore_revisions::created_at.eq(Utc::now().naive_utc()),
        ))
        .execute(&mut conn)
        .expect("revision");
    diesel::update(world_lore_entries::table.find(entry))
        .set((
            world_lore_entries::content.eq(&content),
            world_lore_entries::current_revision_id.eq(revision),
        ))
        .execute(&mut conn)
        .expect("content");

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
fn player_with_character(
    conn: &mut PgConnection,
    world: Uuid,
    scene: Uuid,
    label: &str,
) -> (Uuid, Uuid) {
    use crate::schema::{world_actor_claims, world_actors, world_members};
    let user = insert_test_user(conn);
    insert_test_world_member(conn, world, user, "Player");
    let actor = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    diesel::insert_into(world_actors::table)
        .values((
            world_actors::origin.eq(crate::compendium::origin::ContentOrigin::Authored),
            world_actors::id.eq(actor),
            world_actors::world_id.eq(world),
            world_actors::scene_id.eq(scene),
            world_actors::actor_type.eq("character"),
            world_actors::game_system_id.eq("dnd5e"),
            world_actors::label.eq(label),
            world_actors::created_by.eq(user),
            world_actors::owned_by.eq(user),
            world_actors::is_public.eq(false),
            world_actors::is_npc.eq(false),
            world_actors::created_at.eq(now),
            world_actors::updated_at.eq(now),
        ))
        .execute(conn)
        .expect("character");
    let member: Uuid = world_members::table
        .filter(world_members::world_id.eq(world))
        .filter(world_members::user_id.eq(user))
        .select(world_members::id)
        .first(conn)
        .expect("member");
    diesel::insert_into(world_actor_claims::table)
        .values((
            world_actor_claims::id.eq(Uuid::now_v7()),
            world_actor_claims::actor_id.eq(actor),
            world_actor_claims::world_member_id.eq(member),
            world_actor_claims::claimed_at.eq(Utc::now()),
        ))
        .execute(conn)
        .expect("claim");
    (user, actor)
}

/// Spec 108 US4 (T038): a secret shown to one character, then to all,
/// then taken back; its words, and its links, follow exactly that.
#[test]
fn a_secret_follows_who_it_was_shown_to_and_its_links_with_it() {
    use crate::auth::viewer::Viewer;
    use crate::graphql::backlinks::backlinks_sync;
    use crate::graphql::lore_reader::SecretSight;
    use crate::graphql::lore_secrets::*;
    use crate::markdown::links::{LinkReader, LinkTarget};

    let mut conn = try_test_connection().expect("the test database");
    let gm = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    let scene = crate::test_support::insert_test_scene(&mut conn, world, gm);
    let (wren, wren_pc) = player_with_character(&mut conn, world, scene, "Wren");
    let (bram, _) = player_with_character(&mut conn, world, scene, "Bram");

    let target = insert_test_lore_entry(&mut conn, world, gm);
    diesel::update(world_lore_entries::table.find(target))
        .set((
            world_lore_entries::title.eq("The Humming Order"),
            world_lore_entries::hidden.eq(false),
        ))
        .execute(&mut conn)
        .unwrap();
    let entry = insert_test_lore_entry(&mut conn, world, gm);
    let content = format!(
        "The {OPEN_WORD} hangs crooked.\n\n:::secret ab12cd\nThe familiar is {SECRET_WORD}, sworn to [[The Humming Order]].\n:::\n"
    );
    diesel::update(world_lore_entries::table.find(entry))
        .set((
            world_lore_entries::title.eq("The Cracked Cauldron"),
            world_lore_entries::content.eq(&content),
            world_lore_entries::hidden.eq(true),
        ))
        .execute(&mut conn)
        .unwrap();
    // The entry itself is shown to everyone; its secret is not.
    crate::graphql::reveals::reveal_sync(
        &mut conn,
        world,
        gm,
        crate::auth::reveals::RevealTarget::LoreEntry,
        entry,
        &[],
    )
    .unwrap()
    .unwrap();
    crate::markdown::links::reindex_lore_entry(
        &mut conn,
        world,
        entry,
        &content,
        &LinkReader::game_master(),
    )
    .unwrap();

    let sees = |conn: &mut PgConnection, user: Uuid| {
        let viewer = Viewer::caller(user, false);
        let words = SecretSight::for_viewer(conn, &viewer, world).content(entry, &content);
        let reader = LinkReader::for_viewer(conn, viewer, world).unwrap();
        let linked = !backlinks_sync(conn, world, LinkTarget::LoreEntry(target), &reader)
            .unwrap()
            .is_empty();
        assert_eq!(words.contains(SECRET_WORD), linked, "words and links agree");
        linked
    };
    let game_master = Viewer::caller(gm, false);
    assert!(sees(&mut conn, gm));
    assert!(!sees(&mut conn, wren) && !sees(&mut conn, bram));

    // A player may not show a secret.
    assert!(
        reveal_lore_secret_sync(
            &mut conn,
            &Viewer::caller(wren, false),
            entry,
            "ab12cd",
            &[]
        )
        .is_err()
    );
    // Nor may anyone show a secret the entry does not have.
    assert!(reveal_lore_secret_sync(&mut conn, &game_master, entry, "zzzzzz", &[]).is_err());

    let shown =
        reveal_lore_secret_sync(&mut conn, &game_master, entry, "ab12cd", &[wren_pc]).unwrap();
    assert_eq!(shown.secrets[0].reveals.len(), 1);
    assert!(sees(&mut conn, wren) && !sees(&mut conn, bram));

    let all = reveal_lore_secret_sync(&mut conn, &game_master, entry, "ab12cd", &[]).unwrap();
    assert!(sees(&mut conn, bram));
    for reveal in &all.secrets[0].reveals {
        assert!(crate::graphql::reveals::withdraw_sync(&mut conn, world, gm, reveal.id).unwrap());
    }
    assert!(!sees(&mut conn, wren) && !sees(&mut conn, bram));

    let record = lore_secrets_sync(&mut conn, &game_master, entry).unwrap();
    let actions: Vec<&str> = record.log.iter().map(|l| l.action.as_str()).collect();
    assert_eq!(actions.iter().filter(|a| **a == "reveal").count(), 2);
    assert_eq!(actions.iter().filter(|a| **a == "withdraw").count(), 2);
    assert!(lore_secrets_sync(&mut conn, &Viewer::caller(wren, false), entry).is_err());

    // A secret shown never shows a hidden entry: only the entry's own
    // reveal does.
    let hidden = insert_test_lore_entry(&mut conn, world, gm);
    diesel::update(world_lore_entries::table.find(hidden))
        .set((
            world_lore_entries::hidden.eq(true),
            world_lore_entries::content.eq(":::secret zz99yy\nPssst.\n:::\n"),
        ))
        .execute(&mut conn)
        .unwrap();
    reveal_lore_secret_sync(&mut conn, &game_master, hidden, "zz99yy", &[]).unwrap();
    let visible = crate::auth::lore_visibility::is_lore_visible_sync(
        &mut conn,
        Viewer::caller(bram, false),
        hidden,
    )
    .unwrap();
    assert!(!visible, "a secret's reveal is not the entry's");
}

/// Spec 108 (FR-029): a player's note is theirs alone.
#[test]
fn a_private_note_is_seen_by_no_one_else() {
    use crate::auth::viewer::Viewer;
    use crate::graphql::lore_secrets::*;

    let mut conn = try_test_connection().expect("the test database");
    let gm = insert_test_user(&mut conn);
    let world = insert_test_world(&mut conn, gm);
    insert_test_world_member(&mut conn, world, gm, "Owner");
    let scene = crate::test_support::insert_test_scene(&mut conn, world, gm);
    let (wren, _) = player_with_character(&mut conn, world, scene, "Wren");
    let (bram, _) = player_with_character(&mut conn, world, scene, "Bram");
    let entry = insert_test_lore_entry(&mut conn, world, gm);
    diesel::update(world_lore_entries::table.find(entry))
        .set(world_lore_entries::hidden.eq(false))
        .execute(&mut conn)
        .unwrap();

    let note = set_my_lore_note_sync(
        &mut conn,
        Viewer::caller(wren, false),
        entry,
        "Hesk owes us.",
    )
    .unwrap()
    .unwrap();
    assert_eq!(note.body, "Hesk owes us.");
    let mine = my_lore_note_sync(&mut conn, Viewer::caller(wren, false), entry).unwrap();
    assert_eq!(mine.unwrap().body, "Hesk owes us.");
    assert!(
        my_lore_note_sync(&mut conn, Viewer::caller(bram, false), entry)
            .unwrap()
            .is_none()
    );
    assert!(
        my_lore_note_sync(&mut conn, Viewer::caller(gm, false), entry)
            .unwrap()
            .is_none()
    );
    assert!(
        set_my_lore_note_sync(&mut conn, Viewer::caller(wren, false), entry, "   ")
            .unwrap()
            .is_none()
    );
    assert!(
        my_lore_note_sync(&mut conn, Viewer::caller(wren, false), entry)
            .unwrap()
            .is_none()
    );
}
