//! Spec 117 T008, T011, T020, T024, T031, T033: the assistant lore reads,
//! through GraphQL as a member of the world.

use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

use super::LoreAssistantQuery;
use crate::auth_middleware::AuthenticatedUser;
use crate::test_support::pg::{
    TestDb, insert_test_lore_entry, insert_test_user, insert_test_world, insert_test_world_member,
    test_db,
};
use crate::test_support::test_app_state;

const SECRET_WORD: &str = "Quillfeather";

fn schema() -> Schema<LoreAssistantQuery, EmptyMutation, EmptySubscription> {
    Schema::build(LoreAssistantQuery, EmptyMutation, EmptySubscription)
        .data(test_app_state())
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

/// The answer's data, or the first error's code.
async fn ask(user: Uuid, query: &str, vars: Value) -> Result<Value, String> {
    let response = schema()
        .execute(
            Request::new(query)
                .variables(async_graphql::Variables::from_json(vars))
                .data(person(user)),
        )
        .await;
    match response.errors.first() {
        Some(e) => Err(e
            .extensions
            .as_ref()
            .and_then(|x| x.get("code"))
            .map_or_else(
                || e.message.clone(),
                |c| c.to_string().trim_matches('"').to_owned(),
            )),
        None => Ok(response.data.into_json().unwrap()),
    }
}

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

/// An entry with `title`, `content` (saved as its one revision) and
/// `hidden`. Returns its id and revision.
fn entry(db: &mut TestDb, t: &Table, title: &str, content: &str, hidden: bool) -> (Uuid, Uuid) {
    let id = insert_test_lore_entry(db, t.world, t.gm);
    let revision = revise(db, id, t.gm, content);
    let title = title.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_lore_entries SET title = $2, hidden = $3 WHERE id = $1",
                id,
                title,
                hidden,
            )
            .execute(c)
            .await
            .expect("entry");
        })
    });
    (id, revision)
}

/// A new revision of `id` holding `content`, made current.
fn revise(db: &mut TestDb, id: Uuid, author: Uuid, content: &str) -> Uuid {
    let content = content.to_owned();
    db.run(move |c| {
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
                author,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("revision");
            sqlx::query!(
                "UPDATE world_lore_entries
                 SET content = $2, current_revision_id = $3, updated_at = $4 WHERE id = $1",
                id,
                content,
                revision,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("content");
            revision
        })
    })
}

fn sql(db: &mut TestDb, statement: &'static str, id: Uuid, text: Option<String>) {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query(statement)
                .bind(id)
                .bind(text)
                .execute(c)
                .await
                .expect(statement);
        })
    });
}

// --- US1: by id ---------------------------------------------------------------

const BY_ID: &str = r#"query($w: UUID!, $id: UUID!) {
  loreEntryById(worldId: $w, id: $id) {
    id title content hidden currentRevisionId aliases tags kind
  }
}"#;

#[tokio::test]
async fn an_entry_by_id_is_its_text_as_the_reader_may_see_it() {
    let mut db = test_db();
    let t = table(&mut db);
    let body = format!("Open words.\n\n:::secret ab12cd\nThe familiar is {SECRET_WORD}.\n:::\n");
    let (id, revision) = entry(&mut db, &t, "Mother Hesk", &body, false);
    sql(
        &mut db,
        "INSERT INTO world_lore_aliases (id, world_id, lore_entry_id, alias)
         SELECT gen_random_uuid(), world_id, id, $2 FROM world_lore_entries WHERE id = $1",
        id,
        Some("Hesk".into()),
    );

    let gm = ask(t.gm, BY_ID, json!({"w": t.world, "id": id}))
        .await
        .unwrap();
    let gm = &gm["loreEntryById"];
    assert_eq!(gm["title"], "Mother Hesk");
    assert_eq!(gm["currentRevisionId"], revision.to_string());
    assert_eq!(gm["aliases"], json!(["Hesk"]));
    assert!(gm["content"].as_str().unwrap().contains(SECRET_WORD));

    let player = ask(t.player, BY_ID, json!({"w": t.world, "id": id}))
        .await
        .unwrap();
    let text = player["loreEntryById"]["content"].as_str().unwrap();
    assert!(text.contains("Open words."), "{text}");
    assert!(
        !text.contains(SECRET_WORD) && !text.contains("ab12cd"),
        "{text}"
    );
}

#[tokio::test]
async fn hidden_deleted_foreign_and_made_up_ids_are_answered_alike() {
    let mut db = test_db();
    let t = table(&mut db);
    let (hidden, _) = entry(&mut db, &t, "The Plot", "Shh.", true);
    let (deleted, _) = entry(&mut db, &t, "Gone", "", false);
    sql(
        &mut db,
        "DELETE FROM world_lore_entries WHERE id = $1 AND $2::text IS NULL",
        deleted,
        None::<String>,
    );
    let other = table(&mut db);
    let (foreign, _) = entry(&mut db, &other, "Elsewhere", "", false);

    for id in [hidden, deleted, foreign, Uuid::new_v4()] {
        let answer = ask(t.player, BY_ID, json!({"w": t.world, "id": id}))
            .await
            .unwrap();
        assert_eq!(answer["loreEntryById"], Value::Null, "{id}");
    }
    // Whoever runs the world reads the hidden one, and still not another's.
    let gm = ask(t.gm, BY_ID, json!({"w": t.world, "id": hidden}))
        .await
        .unwrap();
    assert_eq!(gm["loreEntryById"]["hidden"], true);
    let gm = ask(t.gm, BY_ID, json!({"w": t.world, "id": foreign}))
        .await
        .unwrap();
    assert_eq!(gm["loreEntryById"], Value::Null);
}

#[tokio::test]
async fn a_stranger_to_the_world_is_refused() {
    let mut db = test_db();
    let t = table(&mut db);
    let (id, _) = entry(&mut db, &t, "Open", "", false);
    let stranger = insert_test_user(&mut db);
    assert!(
        ask(stranger, BY_ID, json!({"w": t.world, "id": id}))
            .await
            .is_err()
    );
}

// --- US2: search --------------------------------------------------------------

const SEARCH: &str = r#"query($w: UUID!, $q: String!, $first: Int, $after: String) {
  searchLoreEntries(worldId: $w, query: $q, first: $first, after: $after) {
    nodes { id title excerpt hasCover }
    nextCursor
  }
}"#;

#[tokio::test]
async fn search_pages_through_every_hit_once() {
    let mut db = test_db();
    let t = table(&mut db);
    let mut made = Vec::new();
    for n in 0..23 {
        made.push(
            entry(
                &mut db,
                &t,
                &format!("Bridge {n}"),
                "Stone and wool.",
                false,
            )
            .0,
        );
    }
    entry(&mut db, &t, "Unrelated", "Nothing here.", false);

    let mut seen = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = ask(
            t.player,
            SEARCH,
            json!({"w": t.world, "q": "WOOL", "first": 10, "after": after}),
        )
        .await
        .unwrap();
        let page = &page["searchLoreEntries"];
        for node in page["nodes"].as_array().unwrap() {
            assert!(
                node["excerpt"]
                    .as_str()
                    .unwrap()
                    .to_lowercase()
                    .contains("wool")
            );
            seen.push(node["id"].as_str().unwrap().parse::<Uuid>().unwrap());
        }
        match page["nextCursor"].as_str() {
            Some(cursor) => after = Some(cursor.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen.len(), 23);
    made.sort();
    seen.sort();
    assert_eq!(seen, made);
}

#[tokio::test]
async fn search_finds_nothing_a_player_may_not_see() {
    let mut db = test_db();
    let t = table(&mut db);
    entry(&mut db, &t, "Draft", &format!("{SECRET_WORD} plots."), true);
    let body = format!("Open.\n\n:::secret ab12cd\n{SECRET_WORD} again.\n:::\n");
    entry(&mut db, &t, "Hesk", &body, false);

    let player = ask(t.player, SEARCH, json!({"w": t.world, "q": SECRET_WORD}))
        .await
        .unwrap();
    assert_eq!(player["searchLoreEntries"]["nodes"], json!([]));
    let gm = ask(t.gm, SEARCH, json!({"w": t.world, "q": SECRET_WORD}))
        .await
        .unwrap();
    assert_eq!(
        gm["searchLoreEntries"]["nodes"].as_array().unwrap().len(),
        2
    );
    assert!(
        ask(
            t.gm,
            SEARCH,
            json!({"w": t.world, "q": "x", "after": "nonsense"})
        )
        .await
            == Err("BAD_REQUEST".into())
    );
}

// --- US5: the index -----------------------------------------------------------

const INDEX: &str = r#"query($w: UUID!, $imagery: LoreImageryGap, $kind: String, $parent: UUID, $first: Int, $after: String) {
  loreEntryIndex(worldId: $w, imagery: $imagery, kind: $kind, parentId: $parent, first: $first, after: $after) {
    nodes { title hasCover hasLead hasLeadCaption aliasCount }
    nextCursor
  }
}"#;

async fn titles(user: Uuid, vars: Value) -> Vec<String> {
    let answer = ask(user, INDEX, vars).await.unwrap();
    answer["loreEntryIndex"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn the_index_filters_by_imagery_kind_and_parent() {
    let mut db = test_db();
    let t = table(&mut db);
    let (city, _) = entry(&mut db, &t, "City", "", false);
    let (bare, _) = entry(&mut db, &t, "Bare", "", false);
    let (captioned, _) = entry(&mut db, &t, "Captioned", "", false);
    let (uncaptioned, _) = entry(&mut db, &t, "Uncaptioned", "", false);
    entry(&mut db, &t, "Secret Draft", "", true);
    // Each entry's one picture shares the entry's id, for brevity.
    for id in [city, captioned, uncaptioned] {
        sql(
            &mut db,
            "INSERT INTO world_lore_image_assets
                 (id, lore_entry_id, uploaded_by, content_type, byte_size)
             SELECT $1, $1, created_by, coalesce($2, 'image/webp'), 10
             FROM world_lore_entries WHERE id = $1",
            id,
            None::<String>,
        );
    }
    for id in [city, captioned, uncaptioned] {
        sql(
            &mut db,
            "UPDATE world_lore_entries SET cover_asset_id = $1, kind = $2 WHERE id = $1",
            id,
            Some("place".into()),
        );
    }
    sql(
        &mut db,
        "UPDATE world_lore_entries SET lead_asset_id = id, lead_caption = $2 WHERE id = $1",
        captioned,
        Some("A view.".into()),
    );
    sql(
        &mut db,
        "UPDATE world_lore_entries SET lead_asset_id = id, lead_caption = $2 WHERE id = $1",
        uncaptioned,
        Some("  ".into()),
    );
    sql(
        &mut db,
        "UPDATE world_lore_entries SET parent_id = $1 WHERE id = $2::text::uuid",
        city,
        Some(bare.to_string()),
    );

    let w = t.world;
    assert_eq!(
        titles(t.player, json!({"w": w})).await,
        ["Bare", "Captioned", "City", "Uncaptioned"]
    );
    assert_eq!(titles(t.gm, json!({"w": w})).await.len(), 5);
    assert_eq!(
        titles(t.player, json!({"w": w, "imagery": "NO_COVER"})).await,
        ["Bare"]
    );
    assert_eq!(
        titles(t.player, json!({"w": w, "imagery": "NO_LEAD"})).await,
        ["Bare", "City"]
    );
    assert_eq!(
        titles(t.player, json!({"w": w, "imagery": "LEAD_WITHOUT_CAPTION"})).await,
        ["Uncaptioned"]
    );
    assert_eq!(
        titles(
            t.player,
            json!({"w": w, "kind": "place", "imagery": "NO_LEAD"})
        )
        .await,
        ["City"]
    );
    assert_eq!(
        titles(t.player, json!({"w": w, "parent": city})).await,
        ["Bare"]
    );

    let first = ask(t.player, INDEX, json!({"w": w, "first": 3}))
        .await
        .unwrap();
    let cursor = first["loreEntryIndex"]["nextCursor"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        titles(t.player, json!({"w": w, "first": 3, "after": cursor})).await,
        ["Uncaptioned"]
    );
}

// --- US6: several at once -----------------------------------------------------

const BATCH: &str = r#"query($w: UUID!, $ids: [UUID!]!) {
  loreEntriesByIds(worldId: $w, ids: $ids) { entries { id title } notFound }
}"#;

#[tokio::test]
async fn several_entries_come_back_in_order_with_the_rest_not_found() {
    let mut db = test_db();
    let t = table(&mut db);
    let (a, _) = entry(&mut db, &t, "A", "", false);
    let (b, _) = entry(&mut db, &t, "B", "", false);
    let (hidden, _) = entry(&mut db, &t, "H", "", true);
    let made_up = Uuid::new_v4();

    let answer = ask(
        t.player,
        BATCH,
        json!({"w": t.world, "ids": [b, hidden, a, made_up, b]}),
    )
    .await
    .unwrap();
    let batch = &answer["loreEntriesByIds"];
    let order: Vec<&str> = batch["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["title"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["B", "A"]);
    assert_eq!(batch["notFound"], json!([hidden, made_up]));

    let many: Vec<Uuid> = (0..51).map(|_| Uuid::new_v4()).collect();
    assert_eq!(
        ask(t.gm, BATCH, json!({"w": t.world, "ids": many})).await,
        Err("TOO_MANY_IDS".into())
    );
}

// --- US8: revisions compared --------------------------------------------------

const DIFF: &str = r#"query($w: UUID!, $from: UUID!, $to: UUID) {
  loreRevisionDiff(worldId: $w, fromRevisionId: $from, toRevisionId: $to) { loreEntryId diff }
}"#;

#[tokio::test]
async fn two_revisions_compare_as_a_diff_without_unseen_secrets() {
    let mut db = test_db();
    let t = table(&mut db);
    let (id, first) = entry(&mut db, &t, "Hesk", "Line one.\n", false);
    let body = format!("Line one, changed.\n\n:::secret ab12cd\n{SECRET_WORD}.\n:::\n");
    let second = revise(&mut db, id, t.gm, &body);

    let gm = ask(
        t.gm,
        DIFF,
        json!({"w": t.world, "from": first, "to": second}),
    )
    .await
    .unwrap();
    let diff = gm["loreRevisionDiff"]["diff"].as_str().unwrap();
    assert!(diff.contains("-Line one.\n+Line one, changed.\n"), "{diff}");
    assert!(diff.contains(SECRET_WORD), "{diff}");

    let player = ask(t.player, DIFF, json!({"w": t.world, "from": first}))
        .await
        .unwrap();
    let diff = player["loreRevisionDiff"]["diff"].as_str().unwrap();
    assert!(diff.contains("+++ current"), "{diff}");
    assert!(
        !diff.contains(SECRET_WORD) && !diff.contains("ab12cd"),
        "{diff}"
    );

    let (other, other_rev) = entry(&mut db, &t, "Other", "x\n", false);
    let _ = other;
    assert_eq!(
        ask(
            t.gm,
            DIFF,
            json!({"w": t.world, "from": first, "to": other_rev})
        )
        .await,
        Err("BAD_REQUEST".into())
    );
    let elsewhere = table(&mut db);
    let (_, foreign) = entry(&mut db, &elsewhere, "Far", "y\n", false);
    let none = ask(t.gm, DIFF, json!({"w": t.world, "from": foreign}))
        .await
        .unwrap();
    assert_eq!(none["loreRevisionDiff"], Value::Null);
}

// --- US9: one section ---------------------------------------------------------

const SECTION: &str = r#"query($w: UUID!, $id: UUID!, $h: String, $a: String) {
  loreEntrySection(worldId: $w, loreEntryId: $id, heading: $h, anchor: $a) {
    found heading anchor markdown headings { text anchor }
  }
}"#;

#[tokio::test]
async fn a_section_is_read_by_heading_or_anchor() {
    let mut db = test_db();
    let t = table(&mut db);
    let body = format!(
        "# City\n\nIntro.\n\n## Districts\n\nMany.\n\n:::secret ab12cd\n## {SECRET_WORD}\n\nHidden.\n:::\n\n## Trade\n\nWool.\n"
    );
    let (id, _) = entry(&mut db, &t, "City", &body, false);

    let found = ask(
        t.player,
        SECTION,
        json!({"w": t.world, "id": id, "h": "trade"}),
    )
    .await
    .unwrap();
    let s = &found["loreEntrySection"];
    assert_eq!(s["found"], true);
    assert_eq!(s["anchor"], "h-trade");
    assert_eq!(s["markdown"], "## Trade\n\nWool.\n");

    // A heading inside a secret the player may not see is no heading for them.
    let missing = ask(
        t.player,
        SECTION,
        json!({"w": t.world, "id": id, "h": SECRET_WORD}),
    )
    .await
    .unwrap();
    let s = &missing["loreEntrySection"];
    assert_eq!(s["found"], false);
    let listed = s["headings"].to_string();
    assert!(
        listed.contains("h-districts") && !listed.contains(SECRET_WORD),
        "{listed}"
    );

    let gm = ask(
        t.gm,
        SECTION,
        json!({"w": t.world, "id": id, "a": format!("h-{}", SECRET_WORD.to_lowercase())}),
    )
    .await
    .unwrap();
    assert_eq!(gm["loreEntrySection"]["found"], true);

    assert_eq!(
        ask(t.gm, SECTION, json!({"w": t.world, "id": id})).await,
        Err("BAD_REQUEST".into())
    );
}
