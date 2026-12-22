//! Every root mutation and subscription refuses a paused world, or says why
//! it does not (spec 051 T027/T036, contracts/live-play-lock.md).
//!
//! # Why this exists
//!
//! There is no choke point a pause can hang on (research R2). The gate is
//! called resolver by resolver, beside each one's role check, so the only way
//! to know the list is whole is to make it closed. This is the third use of the
//! pattern `admin_surface_tests` and `disabled_surface_tests` established, with
//! the same two halves:
//!
//! 1. **Nothing is unclassified.** Every root `Mutation` and `Subscription`
//!    field, read from the schema, is in exactly one of [`GATED`],
//!    [`NOT_WORLD_SCOPED`] and [`OPERATOR`]. A field added to the schema and to
//!    no table fails the build; so does one in two.
//! 2. **The classification is honest.** Every [`GATED`] entry is *executed*
//!    against a paused world, as its Game Master and as a site admin who is a
//!    member, and must answer `WORLD_PLAY_PAUSED`.
//!
//! # Why the fixture lives in the table
//!
//! The plan names the weak point: a second, hand-kept list of requests that
//! drifts from the first. So there is no second list. A [`GATED`] entry *is*
//! its request, and a name cannot be gated without saying how it is called.
//! What can still drift is the request itself — a document calling some other
//! field, or failing validation — and `every_gated_request_calls_its_own_field`
//! and the assertion on the code catch both: a request that never reached its
//! resolver has no code.
//!
//! # Reads
//!
//! Queries are not in these tables. Read-only world queries stay answered
//! while paused (FR-024, *readable, not editable*), including `worldPlayState`,
//! which is how the notice learns a pause was lifted. The two queries that
//! *start play* — `worldSyncPlan` and `worldEventsSince` — are gated, and are
//! listed in [`GATED`] explicitly.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use async_graphql::Request;
use futures_util::StreamExt as _;
use serde_json::Value;
use uuid::Uuid;

use crate::auth_middleware::AuthenticatedUser;
use crate::compendium::origin::ContentOrigin;
use crate::play_pause::gate::WORLD_PLAY_PAUSED;
use crate::play_pause::{TriggerDetail, pause_world_pg};
use crate::state::AppState;
use crate::test_support::pg::{
    insert_test_user, insert_test_world, insert_test_world_member, test_db,
};

use crate::graphql::play_pause_surface_tables::*;

fn sdl() -> String {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .finish()
    .sdl()
}

/// Every field of a root type, read from the SDL. Descriptions are stripped
/// first for the reason `admin_surface_tests::root_fields` gives: prose wraps
/// across lines and reads like a field declaration.
fn root_fields(sdl: &str, type_name: &str) -> Vec<String> {
    let mut stripped = String::with_capacity(sdl.len());
    let mut in_description = false;
    for line in sdl.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("\"\"\"") {
            let fenced = trimmed.len() > 3 && trimmed.ends_with("\"\"\"");
            if !fenced {
                in_description = !in_description;
            }
            continue;
        }
        if !in_description {
            stripped.push_str(line);
            stripped.push('\n');
        }
    }

    let Some(start) = stripped.find(&format!("type {type_name} {{")) else {
        return Vec::new();
    };
    let body = &stripped[start..];
    let body = &body[body.find('{').unwrap() + 1..body.find("\n}").unwrap()];

    // A field starts at depth zero: its name, then `(` or `:`. Arguments may
    // span lines, so depth is tracked across the whole body.
    let mut fields = Vec::new();
    let mut depth = 0usize;
    let mut name = String::new();
    // A directive's name (`@mcp(...)` after a field's type) is followed by
    // `(` too, and is not a field.
    let mut directive = false;
    for c in body.chars() {
        match c {
            '@' if depth == 0 => {
                directive = true;
                name.clear();
            }
            '(' => {
                if depth == 0 && !name.is_empty() && !directive {
                    fields.push(std::mem::take(&mut name));
                }
                name.clear();
                directive = false;
                depth += 1;
            }
            ')' => depth -= 1,
            ':' if depth == 0 => {
                if !name.is_empty() {
                    fields.push(std::mem::take(&mut name));
                }
                // Skip the type: everything to the end of the line.
                name.clear();
            }
            c if depth == 0 && (c.is_alphanumeric() || c == '_') => name.push(c),
            '\n' if depth == 0 => {
                name.clear();
                directive = false;
            }
            _ if depth == 0 => name.clear(),
            _ => {}
        }
    }
    // The type after each colon was collected as a "name" and cleared at the
    // newline; the pushes above only ever fire on a name followed by `(` or
    // `:`, which a type never is.
    fields
}

/// Half one: every root mutation and subscription is in exactly one table.
#[test]
fn every_root_mutation_and_subscription_is_classified_once() {
    let sdl = sdl();
    let mut problems = Vec::new();

    let mutations = root_fields(&sdl, "MutationRoot");
    let subscriptions = root_fields(&sdl, "SubscriptionRoot");
    assert!(
        mutations.len() > 100 && subscriptions.len() > 3,
        "the SDL reader found {} mutations and {} subscriptions; it is reading the wrong thing",
        mutations.len(),
        subscriptions.len(),
    );

    for field in mutations.iter().chain(subscriptions.iter()) {
        let tables: Vec<&str> = [
            ("GATED", GATED.iter().any(|(name, _)| name == field)),
            (
                "NOT_WORLD_SCOPED",
                NOT_WORLD_SCOPED.contains(&field.as_str()),
            ),
            ("OPERATOR", OPERATOR.contains(&field.as_str())),
        ]
        .into_iter()
        .filter_map(|(table, listed)| listed.then_some(table))
        .collect();
        match tables.as_slice() {
            [_] => {}
            [] => problems.push(format!("{field}: in no table")),
            many => problems.push(format!("{field}: in {}", many.join(" and "))),
        }
    }

    for query in PLAY_STARTING_QUERIES {
        if !GATED.iter().any(|(name, _)| name == query) {
            problems.push(format!("{query}: starts play, and must be GATED"));
        }
    }

    assert!(
        problems.is_empty(),
        "every root mutation and subscription is gated against a paused world, \
         or listed in NOT_WORLD_SCOPED or OPERATOR with a reason:\n  {}",
        problems.join("\n  "),
    );
}

/// The tables name fields that exist, and nothing twice.
#[test]
fn the_tables_name_fields_that_exist() {
    let sdl = sdl();
    let mut all: HashSet<String> = root_fields(&sdl, "MutationRoot").into_iter().collect();
    all.extend(root_fields(&sdl, "SubscriptionRoot"));

    let mut seen = HashSet::new();
    for name in GATED
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !PLAY_STARTING_QUERIES.contains(name))
        .chain(NOT_WORLD_SCOPED.iter().copied())
        .chain(OPERATOR.iter().copied())
    {
        assert!(
            all.contains(name),
            "`{name}` is not a root mutation or subscription. Renamed or removed? \
             A stale entry tests nothing."
        );
        assert!(seen.insert(name), "`{name}` is listed twice");
    }
    for name in PLAY_STARTING_QUERIES {
        assert!(
            root_fields(&sdl, "QueryRoot").iter().any(|f| f == name),
            "`{name}` is not a root query"
        );
    }
}

/// A request that calls some other field would pass for the wrong reason.
#[test]
fn every_gated_request_calls_its_own_field() {
    for (name, document) in GATED {
        if let Some(upload) = document.strip_prefix("UPLOAD ") {
            assert_eq!(upload, *name, "the upload marker names its own field");
            continue;
        }
        let selection = &document[document.find('{').expect("a selection") + 1..];
        let called: String = selection
            .trim_start()
            .chars()
            .take_while(|c| c.is_alphanumeric())
            .collect();
        assert_eq!(called, *name, "GATED `{name}`'s request calls `{called}`");
    }
}

/// An exception for a field that is not gated is a stale exception.
#[test]
fn every_caller_exception_names_a_gated_field() {
    for (name, callers, reason) in CALLED_AS {
        assert!(
            GATED.iter().any(|(field, _)| field == name),
            "CALLED_AS names `{name}`, which is not GATED"
        );
        assert!(!callers.is_empty() && !reason.is_empty());
    }
}

// --- half two -------------------------------------------------------------

fn schema(state: AppState) -> crate::graphql::AppSchema {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .data(state)
    .finish()
}

fn caller(user_id: Uuid, is_admin: bool) -> AuthenticatedUser {
    AuthenticatedUser {
        user_id,
        session_id: Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin,
        role: "User".to_string(),
        disabled: false,
    }
}

/// Run one document and return its first response as JSON. Subscriptions
/// answer their refusal at once; a stream that says nothing for five seconds
/// was opened, which is the finding.
async fn first_response(schema: &crate::graphql::AppSchema, request: Request) -> Value {
    let mut stream = schema.execute_stream(request);
    let response = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .map(|response| response.expect("one response"));
    match response {
        Ok(response) => serde_json::to_value(&response).unwrap(),
        Err(_) => serde_json::json!({ "timedOut": true }),
    }
}

/// Seed data for the owner, answering with the named field's JSON.
async fn seed_one(
    schema: &crate::graphql::AppSchema,
    owner: Uuid,
    document: &str,
    field: &str,
) -> Value {
    let response = first_response(schema, Request::new(document).data(caller(owner, false))).await;
    assert!(
        response.get("errors").is_none(),
        "seeding `{field}` failed: {response}"
    );
    response["data"][field].clone()
}

fn fill(template: &str, ids: &BTreeMap<&'static str, String>) -> String {
    let mut filled = template.to_string();
    for (key, value) in ids {
        filled = filled.replace(&format!("{{{key}}}"), value);
    }
    filled
}

/// A world with one of everything the gated requests name, made through the
/// schema where it can be, so each row is one the resolvers themselves wrote.
async fn seed(
    state: &AppState,
    schema: &crate::graphql::AppSchema,
    owner: Uuid,
    world: Uuid,
    player: Uuid,
) -> BTreeMap<&'static str, String> {
    let mut ids: BTreeMap<&'static str, String> = BTreeMap::new();
    ids.insert("world", world.to_string());
    ids.insert("player", player.to_string());

    // A system, for the resolvers that read one before anything else, and a
    // book on the owner's shelf running it, switched on below.
    {
        sqlx::query!(
            "UPDATE worlds SET game_system_id = $2 WHERE id = $1",
            world,
            "test-system",
        )
        .execute(&state.pg)
        .await
        .unwrap();
        let book = import_empty_book(state, owner).await;
        ids.insert("compendium", book.to_string());
    }

    macro_rules! make {
        ($key:literal, $field:literal, $doc:expr, $pick:expr) => {{
            let value = seed_one(schema, owner, &fill($doc, &ids), $field).await;
            let pick: fn(&Value) -> &Value = $pick;
            let id = pick(&value)
                .as_str()
                .unwrap_or_else(|| panic!("seeding {} gave {value}", $key))
                .to_string();
            ids.insert($key, id);
        }};
    }

    make!(
        "scene",
        "createScene",
        r#"mutation { createScene(input: { worldId: "{world}", name: "Seeded" }) { sceneId } }"#,
        |v| &v["sceneId"]
    );
    make!(
        "level",
        "createSceneLevel",
        r#"mutation { createSceneLevel(input: { sceneId: "{scene}", name: "Seeded" }) { levelId } }"#,
        |v| &v["levelId"]
    );
    make!(
        "token",
        "createToken",
        r#"mutation { createToken(input: { sceneId: "{scene}", x: 0, y: 0 }) { tokenId } }"#,
        |v| &v["tokenId"]
    );
    make!(
        "wall",
        "createWall",
        r#"mutation { createWall(input: { sceneId: "{scene}", x1: 0, y1: 0, x2: 1, y2: 1 }) { wallId } }"#,
        |v| &v["wallId"]
    );
    make!(
        "door",
        "createWall",
        r#"mutation { createWall(input: { sceneId: "{scene}", x1: 2, y1: 0, x2: 3, y2: 1, doorState: CLOSED }) { wallId } }"#,
        |v| &v["wallId"]
    );
    make!(
        "light",
        "createLightSource",
        r#"mutation { createLightSource(input: { sceneId: "{scene}", x: 0, y: 0, radius: 1 }) { lightId } }"#,
        |v| &v["lightId"]
    );
    make!(
        "shape",
        "createShape",
        r#"mutation { createShape(input: { sceneId: "{scene}", kind: RECT, geometry: { x: 0, y: 0, w: 1, h: 1 } }) { shapeId } }"#,
        |v| &v["shapeId"]
    );
    make!(
        "actor",
        "createActor",
        r#"mutation { createActor(input: { worldId: "{world}", label: "Seeded", isNpc: false }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "item",
        "createItem",
        r#"mutation { createItem(input: { worldId: "{world}", name: "Seeded" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "placedItem",
        "createToken",
        r#"mutation { createToken(input: { sceneId: "{scene}", x: 5, y: 5, metadata: { item: "{item}" } }) { tokenId } }"#,
        |v| &v["tokenId"]
    );
    make!(
        "ability",
        "createAbility",
        r#"mutation { createAbility(input: { worldId: "{world}", name: "Seeded", classification: "spell" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "abilityEffect",
        "addAbilityEffect",
        r#"mutation { addAbilityEffect(abilityId: "{ability}", effect: { effectType: HEAL, formula: "1", target: "self" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "itemEffect",
        "addItemEffect",
        r#"mutation { addItemEffect(itemId: "{item}", effect: { effectType: HEAL, formula: "1", target: "self" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "actorAbility",
        "attachAbilityToActor",
        r#"mutation { attachAbilityToActor(input: { actorId: "{actor}", abilityId: "{ability}" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "inventoryEntry",
        "addItemToInventory",
        r#"mutation { addItemToInventory(input: { actorId: "{actor}", itemId: "{item}", quantity: 1 }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "lore",
        "createLoreEntry",
        r#"mutation { createLoreEntry(input: { worldId: "{world}", title: "Seeded", content: "x" }) { id } }"#,
        |v| &v["id"]
    );
    // Spec 105: a reveal to withdraw.
    make!(
        "reveal",
        "reveal",
        r#"mutation { reveal(worldId: "{world}", target: LORE_ENTRY, targetId: "{lore}") { id } }"#,
        |v| &v[0]["id"]
    );
    // Spec 108: a kind, a session's recap and an alias, each looked up
    // before the pause is checked.
    make!(
        "loreKind",
        "createLoreKind",
        r#"mutation { createLoreKind(worldId: "{world}", name: "Seeded", fields: [{ label: "Ruler" }]) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "recap",
        "createSessionRecap",
        r#"mutation { createSessionRecap(worldId: "{world}", title: "Seeded", body: "x") { id } }"#,
        |v| &v["id"]
    );
    make!(
        "loreAlias",
        "addLoreAlias",
        r#"mutation { addLoreAlias(loreEntryId: "{lore}", alias: "Seedling") { id } }"#,
        |v| &v["id"]
    );
    // Spec 113: a second entry, a relationship between the two, and a type.
    make!(
        "loreOther",
        "createLoreEntry",
        r#"mutation { createLoreEntry(input: { worldId: "{world}", title: "Other" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "loreRelationship",
        "addLoreRelationship",
        r#"mutation { addLoreRelationship(input: { sourceEntryId: "{lore}", targetEntryId: "{loreOther}", type: "ally_of" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "loreRelationshipType",
        "createLoreRelationshipType",
        r#"mutation { createLoreRelationshipType(worldId: "{world}", forward: "seeded with", bothWays: true) { key } }"#,
        |v| &v["key"]
    );
    make!(
        "objective",
        "createObjective",
        r#"mutation { createObjective(worldId: "{world}", input: { title: "Seeded" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "objectiveTask",
        "addObjectiveTask",
        r#"mutation { addObjectiveTask(objectiveId: "{objective}", input: { title: "Seeded" }) { tasks { id } } }"#,
        |v| &v["tasks"][0]["id"]
    );
    make!(
        "plannedReward",
        "addPlannedReward",
        r#"mutation { addPlannedReward(objectiveId: "{objective}", input: { kind: TEXT, body: "Seeded" }) { rewards { id } } }"#,
        |v| &v["rewards"][0]["id"]
    );
    make!(
        "rewardGrant",
        "grantReward",
        r#"mutation { grantReward(input: { worldId: "{world}", objectiveId: "{objective}", kind: TEXT, body: "Seeded", actorIds: ["{actor}"] }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "loreRevision",
        "createLoreEntry",
        r#"mutation { createLoreEntry(input: { worldId: "{world}", title: "Revised", content: "x" }) { currentRevisionId } }"#,
        |v| &v["currentRevisionId"]
    );
    make!(
        "collection",
        "createCollection",
        r#"mutation { createCollection(input: { worldId: "{world}", name: "Seeded" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "collectionMember",
        "addCollectionMember",
        r#"mutation { addCollectionMember(input: { collectionId: "{collection}", memberType: "actor", memberId: "{actor}" }) { memberId } }"#,
        |v| &v["memberId"]
    );
    make!(
        "invite",
        "generateInviteCode",
        r#"mutation { generateInviteCode(input: { worldId: "{world}", maxUses: 5 }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "inviteCode",
        "rotateInviteCode",
        r#"mutation { rotateInviteCode(inviteId: "{invite}") { inviteCode } }"#,
        |v| &v["inviteCode"]
    );
    make!(
        "combat",
        "startCombat",
        r#"mutation { startCombat(input: { worldId: "{world}" }) { id } }"#,
        |v| &v["id"]
    );
    make!(
        "combatant",
        "addCombatant",
        r#"mutation { addCombatant(input: { combatId: "{combat}", label: "Seeded" }) { combatants { id } } }"#,
        |v| &v["combatants"][0]["id"]
    );
    seed_one(
        schema,
        owner,
        &fill(
            r#"mutation { switchOnCompendium(worldId: "{world}", compendiumId: "{compendium}") { compendiumId } }"#,
            &ids,
        ),
        "switchOnCompendium",
    )
    .await;
    make!(
        "interactive",
        "createInteractive",
        r#"mutation { createInteractive(input: { sceneId: "{scene}", subjectKind: "door", subjectRef: "{door}", trigger: "click", activation: "requires_approval" }) { interactiveId } }"#,
        |v| &v["interactiveId"]
    );

    // Rows no resolver makes without more than a test can supply: a pending
    // request (a player asks), share links (an agreement to terms), the
    // player's membership row.
    let pg = &state.pg;
    let scene: Uuid = ids["scene"].parse().unwrap();
    let interactive: Uuid = ids["interactive"].parse().unwrap();
    let request = Uuid::now_v7();
    {
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO interaction_requests
               (request_id, interactive_id, scene_id, requested_by, state,
                created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, 'pending', $4, $4, $5, $5)",
            request,
            interactive,
            scene,
            player,
            now,
        )
        .execute(pg)
        .await
        .expect("a pending request");
    }
    ids.insert("request", request.to_string());

    // Spec 046: a pending offer against the seeded token. Made by an attack
    // in play; a test world has no system that declares a defence to hit.
    let offer = Uuid::now_v7();
    {
        let now = chrono::Utc::now().naive_utc();
        let token: Uuid = ids["token"].parse().unwrap();
        sqlx::query!(
            "INSERT INTO world_offers
               (id, world_id, scene_id, target_token_id, target_linked, kind, amount,
                created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, true, 'damage', 1, $5, $5, $6, $6)",
            offer,
            world,
            scene,
            token,
            owner,
            now,
        )
        .execute(pg)
        .await
        .expect("a pending offer");
    }
    ids.insert("offer", offer.to_string());

    // Spec 126: a save waiting for its roll and an effect still running,
    // against the seeded token. Made by `callForSave` in play; a test world
    // has no system that declares saves.
    let (save, effect) = (Uuid::now_v7(), Uuid::now_v7());
    {
        let token: Uuid = ids["token"].parse().unwrap();
        sqlx::query!(
            "INSERT INTO world_active_effects (id, world_id, scene_id, name, created_by, updated_by)
             VALUES ($1, $2, $3, 'Seeded', $4, $4)",
            effect,
            world,
            scene,
            owner,
        )
        .execute(pg)
        .await
        .expect("an active effect");
        sqlx::query!(
            "INSERT INTO world_saves (id, world_id, scene_id, action_id, cause, target_token_id,
                 ability, dc, status, visibility, created_by, updated_by)
             VALUES ($1, $2, $3, $1, 'ad_hoc', $4, 'wisdom', 10, 'awaiting_roll', 'everyone',
                 $5, $5)",
            save,
            world,
            scene,
            token,
            owner,
        )
        .execute(pg)
        .await
        .expect("a save");
    }
    ids.insert("save", save.to_string());
    ids.insert("effect", effect.to_string());

    // Spec 111: an image on the seeded entry, for `removeLoreImage`. The
    // bytes are never read: the row is what the removal checks.
    let lore_image = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_image_assets
           (id, lore_entry_id, uploaded_by, original_filename, content_type, byte_size,
            created_at)
         VALUES ($1, $2, $3, NULL, 'image/png', 1, now())",
        lore_image,
        ids["lore"].parse::<Uuid>().unwrap(),
        owner,
    )
    .execute(pg)
    .await
    .expect("a lore image");
    ids.insert("loreImage", lore_image.to_string());

    // A checked query needs its SQL as a literal, so each call spells out
    // its whole statement (a `tt`, which reaches `query!` unwrapped), and
    // check-sqlx finds the text in the source.
    macro_rules! share {
        ($key:literal, $sql:tt, $of:literal) => {{
            let id = Uuid::now_v7();
            sqlx::query!(
                $sql,
                id,
                ids[$of].parse::<Uuid>().unwrap(),
                format!("pause{}", &id.simple().to_string()[..20]),
                owner,
            )
            .execute(pg)
            .await
            .expect("a share link");
            ids.insert($key, id.to_string());
        }};
    }
    // Spec 048: a piece a player's sheet brought in, waiting on the GM, and
    // sheet import switched on so the apply reaches the pause at all.
    {
        let fields = serde_json::json!({});
        let piece: Uuid = sqlx::query_scalar!(
            r#"INSERT INTO world_staged_content
                 (world_id, player_user_id, kind, name, normalized_name, content_hash,
                  field_values, origin, differs_from, first_actor_id, created_by, updated_by)
               VALUES ($1, $2, 'spell', 'Paused Bolt', 'paused bolt', $3, $4, $5,
                       NULL, NULL, $2, $2)
               RETURNING id"#,
            world,
            player,
            "c".repeat(64),
            fields,
            ContentOrigin::Uploaded as ContentOrigin,
        )
        .fetch_one(pg)
        .await
        .expect("a staged piece");
        ids.insert("staged", piece.to_string());
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO instance_settings (key, value, updated_at, created_at)
             VALUES ($1, 'true', $2, $2)
             ON CONFLICT (key) DO UPDATE SET value = 'true'",
            crate::settings::features::SHEET_IMPORT,
            now,
        )
        .execute(pg)
        .await
        .expect("sheet import on");
    }

    share!(
        "actorShare",
        "INSERT INTO world_actor_shares (id, actor_id, share_code, created_by) VALUES ($1, $2, $3, $4)",
        "actor"
    );
    share!(
        "itemShare",
        "INSERT INTO world_item_shares (id, item_id, share_code, created_by) VALUES ($1, $2, $3, $4)",
        "item"
    );
    share!(
        "abilityShare",
        "INSERT INTO world_ability_shares (id, ability_id, share_code, created_by) VALUES ($1, $2, $3, $4)",
        "ability"
    );
    share!(
        "collectionShare",
        "INSERT INTO world_collection_shares (id, collection_id, share_code, created_by) VALUES ($1, $2, $3, $4)",
        "collection"
    );

    {
        let member: Uuid = sqlx::query_scalar!(
            "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2 LIMIT 1",
            world,
            player,
        )
        .fetch_one(pg)
        .await
        .expect("the player is a member");
        ids.insert("playerMember", member.to_string());
    }
    // Spec 112: image generation on, and a finished picture of the Game
    // Master's waiting to be used on their actor.
    {
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO instance_settings (key, value, updated_at, created_at)
             VALUES ($1, 'true', $2, $2)
             ON CONFLICT (key) DO UPDATE SET value = 'true'",
            crate::settings::features::IMAGE_GENERATION,
            now,
        )
        .execute(pg)
        .await
        .expect("image generation on");
        let actor: Uuid = ids["actor"].parse().expect("the actor");
        let job = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO image_generation_jobs
               (id, world_id, target_kind, target_id, target_role, requested_by,
                requested_by_name, prompt, shape, width, height, state, deadline_at,
                candidate_key, candidate_content_type, candidate_expires_at)
             VALUES ($1, $2, 'actor', $3, 'portrait', $4, 'GM', 'a knight', 'portrait',
                     832, 1216, 'finished', now(), $5, 'image/png',
                     now() + interval '1 day')",
            job,
            world,
            actor,
            owner,
            format!("generated/{job}"),
        )
        .execute(pg)
        .await
        .expect("a finished picture");
        ids.insert("imageJob", job.to_string());

        // Spec 125: the Game Master shares a generator with the world, and
        // the player's request through it waits for their approval.
        let key = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO local_ai_keys (id, user_id, name, token_hash, created_by, updated_by)
             VALUES ($1, $2, 'desktop', $3, $2, $2)",
            key,
            owner,
            &key.as_bytes()[..],
        )
        .execute(pg)
        .await
        .expect("a generator");
        let share = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO connection_shares
               (id, kind, connection_id, world_id, sharer_id, sharer_name, run_mode, targets)
             VALUES ($1, 'local_ai', $2, $3, $4, 'GM', 'waits_for_approval', 'own_characters')",
            share,
            key,
            world,
            owner,
        )
        .execute(pg)
        .await
        .expect("a share");
        let (request, shared_job) = (Uuid::now_v7(), Uuid::now_v7());
        sqlx::query!(
            "INSERT INTO shared_requests
               (id, share_id, world_id, asker_id, asker_name, kind, subject_id, approval)
             VALUES ($1, $2, $3, $4, 'Player', 'local_ai', $5, 'awaiting')",
            request,
            share,
            world,
            player,
            shared_job,
        )
        .execute(pg)
        .await
        .expect("a request");
        sqlx::query!(
            "INSERT INTO image_generation_jobs
               (id, world_id, target_kind, target_id, target_role, requested_by,
                requested_by_name, prompt, shape, width, height, state, deadline_at,
                shared_request_id, shared_by_name)
             VALUES ($1, $2, 'actor', $3, 'portrait', $4, 'Player', 'a knight', 'portrait',
                     832, 1216, 'waiting', now() + interval '1 hour', $5, 'GM')",
            shared_job,
            world,
            actor,
            player,
            request,
        )
        .execute(pg)
        .await
        .expect("a waiting shared picture");
        ids.insert("sharedRequest", request.to_string());
    }

    ids
}

/// A multipart upload, built the way a browser sends one (GraphQL multipart
/// request spec), for the mutations that take a file.
fn upload_request(name: &str, ids: &BTreeMap<&'static str, String>) -> Request {
    let (document, variables) = match name {
        "uploadCanvasImage" => (
            "mutation($f: Upload!, $w: UUID!, $s: UUID!) { uploadCanvasImage(worldId: $w, sceneId: $s, kind: PASTED, file: $f) { __typename } }",
            serde_json::json!({ "f": null, "w": ids["world"], "s": ids["scene"] }),
        ),
        "uploadActorImage" => (
            r#"mutation($f: Upload!, $a: UUID!) { uploadActorImage(actorId: $a, role: "portrait", file: $f) { __typename } }"#,
            serde_json::json!({ "f": null, "a": ids["actor"] }),
        ),
        "uploadLoreImage" => (
            "mutation($f: Upload!, $l: UUID!) { uploadLoreImage(loreEntryId: $l, file: $f) { __typename } }",
            serde_json::json!({ "f": null, "l": ids["lore"] }),
        ),
        "uploadWorldImage" => (
            "mutation($f: Upload!, $w: UUID!) { uploadWorldImage(worldId: $w, role: ICON, file: $f) { __typename } }",
            serde_json::json!({ "f": null, "w": ids["world"] }),
        ),
        "applySheetImport" => (
            r#"mutation($f: Upload!, $a: UUID!) { applySheetImport(actorId: $a, file: $f, planHash: "x") { __typename } }"#,
            serde_json::json!({ "f": null, "a": ids["actor"] }),
        ),
        other => panic!("no upload request for {other}"),
    };
    let mut request =
        Request::new(document).variables(async_graphql::Variables::from_json(variables));
    let mut file = tempfile::tempfile().expect("a temp file");
    std::io::Write::write_all(&mut file, &crate::test_support::tiny_png_bytes()).unwrap();
    request.set_upload(
        "variables.f",
        async_graphql::UploadValue {
            filename: "x.png".to_string(),
            content_type: Some("image/png".to_string()),
            content: file,
        },
    );
    request
}

fn refused(name: &str, response: &Value) -> bool {
    if REPORTS_INSTEAD.contains(&name) {
        return response["data"][name].as_array().is_some_and(|outcomes| {
            !outcomes.is_empty() && outcomes.iter().all(|o| o["reason"] == "PLAY_PAUSED")
        });
    }
    response["errors"].as_array().is_some_and(|errors| {
        errors
            .iter()
            .any(|e| e["extensions"]["code"] == WORLD_PLAY_PAUSED)
    })
}

/// Half two: every gated field, called against a paused world by the one
/// person who runs it and by an operator who plays in it, is refused with
/// the pause's code — and the world records no event while they try.
#[tokio::test]
async fn every_gated_field_refuses_a_paused_world() {
    // The share-link mutations ask whether this instance may publish before
    // anything else, and the answer is process- and database-global. Held for
    // the whole run, as the share tests hold it; see `InstancePublishing`.
    let _publishing =
        crate::graphql::mutations_collection_shares::publishing_gate::publishable_instance();
    let state = crate::test_support::test_app_state();
    let schema = schema(state.clone());

    let mut conn = test_db();
    let owner = insert_test_user(&mut conn);
    let operator = insert_test_user(&mut conn);
    let player = insert_test_user(&mut conn);
    let newcomer = insert_test_user(&mut conn);
    let newcomer_operator = insert_test_user(&mut conn);
    for admin in [operator, newcomer_operator] {
        sqlx::query!("UPDATE users SET is_admin = true WHERE id = $1", admin)
            .execute(&state.pg)
            .await
            .unwrap();
    }
    let world = insert_test_world(&mut conn, owner);
    insert_test_world_member(&mut conn, world, operator, "Player");
    insert_test_world_member(&mut conn, world, player, "Player");

    let ids = seed(&state, &schema, owner, world, player).await;

    let mut conn = state.pg.acquire().await.unwrap();
    pause_world_pg(
        &mut conn,
        operator,
        world,
        "Stopping play.",
        TriggerDetail::operator(),
    )
    .await
    .expect("paused");
    let events_before = world_event_count(&mut conn, world).await;
    drop(conn);

    let mut failures = Vec::new();
    for (name, document) in GATED {
        let callers = CALLED_AS
            .iter()
            .find(|(field, _, _)| field == name)
            .map_or(DEFAULT_CALLERS, |(_, callers, _)| *callers);
        let everyone = callers
            .iter()
            .chain(DEFAULT_CALLERS.iter().filter(|who| !callers.contains(who)));
        for who in everyone {
            let user = match who {
                Who::GameMaster => caller(owner, false),
                Who::SiteAdmin => caller(operator, true),
                Who::Player => caller(player, false),
                Who::Newcomer => caller(newcomer, false),
                Who::NewcomerSiteAdmin => caller(newcomer_operator, true),
            };
            let request = if document.starts_with("UPLOAD ") {
                upload_request(name, &ids)
            } else {
                Request::new(fill(document, &ids))
            };
            let response = first_response(&schema, request.data(user)).await;
            if callers.contains(who) {
                if !refused(name, &response) {
                    failures.push(format!("{name} as {who:?}: {response}"));
                }
            } else if response.get("errors").is_none() {
                failures.push(format!(
                    "{name} as {who:?}, who CALLED_AS says cannot reach it, got through: {response}"
                ));
            }
        }
    }

    let mut conn = state.pg.acquire().await.unwrap();
    assert_eq!(
        world_event_count(&mut conn, world).await,
        events_before,
        "a refused call recorded a world event, so it wrote before it was refused"
    );

    assert!(
        failures.is_empty(),
        "{} gated calls on a paused world were not refused with {WORLD_PLAY_PAUSED}:\n  {}",
        failures.len(),
        failures.join("\n  "),
    );
}

async fn world_event_count(conn: &mut sqlx::PgConnection, world: Uuid) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM world_events WHERE world_id = $1"#,
        world
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

/// A book on `owner`'s shelf with nothing in it, as
/// `compendium::store::import_book_pg` writes one with no entries: the shelf
/// row alone, uploaded, its counts empty.
async fn import_empty_book(state: &AppState, owner: Uuid) -> Uuid {
    sqlx::query_scalar!(
        "INSERT INTO compendiums
           (id, owner_user_id, book_title, source_hash, system_id, origin, parser_version,
            page_count, silent_page_count, entry_counts, created_by, updated_by)
         VALUES ($1, $2, 'Paused Manual', $3, 'test-system', $4, 'surface-test', 1, 0, $5, $2, $2)
         RETURNING id",
        Uuid::now_v7(),
        owner,
        format!("{:0>64}", Uuid::now_v7().simple()),
        ContentOrigin::Uploaded as ContentOrigin,
        serde_json::json!({}),
    )
    .fetch_one(&state.pg)
    .await
    .expect("a book on the shelf")
}
