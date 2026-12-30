//! The world `play_pause_surface_tests` pauses: one of everything its gated
//! requests name. Split from that file for length; read it first.

use super::*;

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

/// A world with one of everything the gated requests name, made through the
/// schema where it can be, so each row is one the resolvers themselves wrote.
pub(super) async fn seed(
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

        // Spec 129: references on, and a location with a view.
        sqlx::query!(
            "INSERT INTO instance_settings (key, value, updated_at, created_at)
             VALUES ($1, 'true', $2, $2)
             ON CONFLICT (key) DO UPDATE SET value = 'true'",
            crate::settings::features::PICTURE_REFERENCES,
            now,
        )
        .execute(pg)
        .await
        .expect("picture references on");
        let place = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_lore_entries
               (id, world_id, title, slug, content, kind, created_by)
             VALUES ($1, $2, 'Paused keep', 'paused-keep', '', $3, $4)",
            place,
            world,
            crate::picture_references::PLACE_KIND,
            owner,
        )
        .execute(pg)
        .await
        .expect("a location");
        ids.insert("place", place.to_string());
        let view = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO lore_place_views
               (id, lore_entry_id, name, words, position, created_by, updated_by)
             VALUES ($1, $2, 'The gate', 'a gate', 0, $3, $3)",
            view,
            place,
            owner,
        )
        .execute(pg)
        .await
        .expect("a view");
        ids.insert("placeView", view.to_string());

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
