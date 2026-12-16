use super::*;
use crate::publishing::an_agreement;

/// SC-003: every member arrives, and the copier owns them (FR-017a).
#[tokio::test]
async fn every_member_type_arrives_owned_by_the_copier() {
    let s = source();
    let code = share_of(&s, &everything(&s), "All five").await;

    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("the copy succeeds");

    assert_eq!(receipt.created.len(), 5, "all five arrived: {receipt:?}");

    let mut kinds: Vec<&str> = receipt
        .created
        .iter()
        .map(|c| c.member_type.as_str())
        .collect();
    kinds.sort();
    assert_eq!(kinds, vec!["ability", "actor", "item", "lore", "scene"]);

    // FR-017a: the copier is the owner, in every table that records one.
    let pg = &s.state.pg;
    for record in &receipt.created {
        let owner: Uuid = match record.member_type.as_str() {
            "ability" => sqlx::query_scalar!(
                "SELECT created_by FROM world_abilities WHERE id = $1",
                record.id
            )
            .fetch_one(pg)
            .await
            .expect("ability"),
            "item" => sqlx::query_scalar!(
                "SELECT created_by FROM world_items WHERE id = $1",
                record.id
            )
            .fetch_one(pg)
            .await
            .expect("item"),
            "actor" => {
                sqlx::query_scalar!("SELECT owned_by FROM world_actors WHERE id = $1", record.id)
                    .fetch_one(pg)
                    .await
                    .expect("actor")
            }
            "lore" => sqlx::query_scalar!(
                "SELECT created_by FROM world_lore_entries WHERE id = $1",
                record.id
            )
            .fetch_one(pg)
            .await
            .expect("lore"),
            "scene" => {
                sqlx::query_scalar!("SELECT owner_id FROM scenes WHERE scene_id = $1", record.id)
                    .fetch_one(pg)
                    .await
                    .expect("scene")
            }
            other => panic!("unexpected member type {other}"),
        };
        assert_eq!(
            owner, s.recipient_id,
            "the copier must own the copied {}",
            record.member_type
        );
    }
}

/// SC-004, across every member type rather than sampled: editing a copy
/// changes nothing at the source, and the reverse.
#[tokio::test]
async fn editing_a_copy_never_reaches_the_source_for_any_type() {
    let s = source();
    let code = share_of(&s, &everything(&s), "Independence").await;

    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let pg = &s.state.pg;

    for record in &receipt.created {
        match record.member_type.as_str() {
            "ability" => {
                sqlx::query!(
                    "UPDATE world_abilities SET name = 'Renamed copy' WHERE id = $1",
                    record.id
                )
                .execute(pg)
                .await
                .expect("rename");
                let source_name = sqlx::query_scalar!(
                    "SELECT name FROM world_abilities WHERE id = $1",
                    s.ability_id
                )
                .fetch_one(pg)
                .await
                .expect("source");
                assert_ne!(source_name, "Renamed copy");
            }
            "item" => {
                sqlx::query!(
                    "UPDATE world_items SET name = 'Renamed copy' WHERE id = $1",
                    record.id
                )
                .execute(pg)
                .await
                .expect("rename");
                let source_name =
                    sqlx::query_scalar!("SELECT name FROM world_items WHERE id = $1", s.item_id)
                        .fetch_one(pg)
                        .await
                        .expect("source");
                assert_ne!(source_name, "Renamed copy");
            }
            "actor" => {
                sqlx::query!(
                    "UPDATE world_actors SET label = 'Renamed copy' WHERE id = $1",
                    record.id
                )
                .execute(pg)
                .await
                .expect("rename");
                let source_name =
                    sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", s.actor_id)
                        .fetch_one(pg)
                        .await
                        .expect("source");
                assert_ne!(source_name, "Renamed copy");
            }
            "lore" => {
                sqlx::query!(
                    "UPDATE world_lore_entries SET content = 'Rewritten by the recipient'
                     WHERE id = $1",
                    record.id
                )
                .execute(pg)
                .await
                .expect("rewrite");
                let source_content = sqlx::query_scalar!(
                    "SELECT content FROM world_lore_entries WHERE id = $1",
                    s.lore_id
                )
                .fetch_one(pg)
                .await
                .expect("source");
                assert_ne!(source_content, "Rewritten by the recipient");
            }
            "scene" => {
                sqlx::query!(
                    "UPDATE scenes SET description = 'Redecorated' WHERE scene_id = $1",
                    record.id
                )
                .execute(pg)
                .await
                .expect("redecorate");
                let source_description: Option<String> = sqlx::query_scalar!(
                    "SELECT description FROM scenes WHERE scene_id = $1",
                    s.scene_id
                )
                .fetch_one(pg)
                .await
                .expect("source");
                assert_ne!(source_description.as_deref(), Some("Redecorated"));
            }
            other => panic!("unexpected member type {other}"),
        }
    }
}

/// FR-014: an actor that knows an included ability knows the **copy** of
/// it, not the original.
#[tokio::test]
async fn an_intra_collection_reference_points_at_the_copy() {
    let s = source();
    {
        let name = sqlx::query_scalar!(
            "SELECT name FROM world_abilities WHERE id = $1",
            s.ability_id
        )
        .fetch_one(&s.state.pg)
        .await
        .expect("ability name");
        know_ability(&s, &name).await;
    }

    let code = share_of(
        &s,
        &[("ability", s.ability_id), ("actor", s.actor_id)],
        "Actor and its ability",
    )
    .await;

    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let copied_actor = receipt
        .created
        .iter()
        .find(|c| c.member_type == "actor")
        .expect("an actor was copied");
    let copied_ability = receipt
        .created
        .iter()
        .find(|c| c.member_type == "ability")
        .expect("an ability was copied");

    let linked: Option<Uuid> = sqlx::query_scalar!(
        "SELECT ability_id FROM world_actor_abilities WHERE actor_id = $1 LIMIT 1",
        copied_actor.id
    )
    .fetch_one(&s.state.pg)
    .await
    .expect("the copied actor's ability link");

    assert_eq!(
        linked,
        Some(copied_ability.id),
        "the copy must know the copied ability, not the source's"
    );
    assert_ne!(linked, Some(s.ability_id), "and not the original");
}

/// FR-015: a reference to something outside the collection is declared,
/// never silently dropped.
#[tokio::test]
async fn a_reference_outside_the_collection_is_declared_as_a_loss() {
    let s = source();
    know_ability(&s, "Forgotten Word").await;

    // The actor goes in; the ability it knows does not.
    let code = share_of(&s, &[("actor", s.actor_id)], "Actor alone").await;

    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    assert!(
        receipt
            .fidelity_notes
            .iter()
            .any(|n| n.contains("Forgotten Word")),
        "the loss must be declared to the recipient: {:?}",
        receipt.fidelity_notes
    );
}

/// FR-017: copying twice produces two independent sets, not a merge.
/// Exercises the scene-name and lore-slug uniqueness paths, which is where
/// a second copy would otherwise collide.
#[tokio::test]
async fn copying_twice_produces_two_independent_sets() {
    let s = source();
    let code = share_of(&s, &everything(&s), "Twice").await;

    let first = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code.clone(),
        s.destination_world_id,
    )
    .await
    .expect("first copy");

    let second = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("second copy must not collide with the first");

    assert_eq!(first.created.len(), second.created.len());
    for a in &first.created {
        for b in &second.created {
            assert_ne!(a.id, b.id, "two copies, not one shared record");
        }
    }
}

/// The edge case the uniqueness handling exists for: a collection copied
/// back into the world it came from is legitimate — duplicating one's own
/// work — and must not collide with the originals.
#[tokio::test]
async fn a_collection_can_be_copied_into_its_own_world() {
    let s = source();
    let code = share_of(&s, &everything(&s), "Back home").await;

    let receipt =
        copy_shared_collection_to_world_impl(&s.state, s.owner_id, false, code, s.world_id)
            .await
            .expect("copying into the source world is legitimate");

    assert_eq!(receipt.created.len(), 5);
    for record in &receipt.created {
        assert_ne!(record.id, s.scene_id);
        assert_ne!(record.id, s.item_id);
        assert_ne!(record.id, s.ability_id);
        assert_ne!(record.id, s.actor_id);
        assert_ne!(record.id, s.lore_id);
    }
}

/// FR-016: authority in the destination is required.
#[tokio::test]
async fn a_recipient_without_authority_cannot_copy() {
    let s = source();
    let code = share_of(&s, &everything(&s), "Not yours").await;

    let stranger = insert_test_user(&mut test_db());

    copy_shared_collection_to_world_impl(&s.state, stranger, false, code, s.destination_world_id)
        .await
        .expect_err("a stranger must not copy into someone else's world");
}

/// FR-013 / SC-006: a revoked link stops a copy, and leaves nothing behind.
#[tokio::test]
async fn a_revoked_link_copies_nothing_at_all() {
    use crate::graphql::mutations_collection_shares::revoke_collection_share_link_impl;

    let s = source();
    let collection = create_collection_impl(
        &s.state,
        s.owner_id,
        false,
        CreateCollectionInput {
            world_id: s.world_id,
            name: "Revoked before copying".to_string(),
            description: None,
        },
    )
    .await
    .expect("created");
    add_collection_member_impl(
        &s.state,
        s.owner_id,
        false,
        AddCollectionMemberInput {
            collection_id: collection.id,
            member_type: "item".to_string(),
            member_id: s.item_id,
        },
    )
    .await
    .expect("added");
    let share = create_collection_share_link_impl(
        &s.state,
        s.owner_id,
        false,
        collection.id,
        &an_agreement(&s.state).await,
    )
    .await
    .expect("shared");

    let items_in_destination = async || {
        sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM world_items WHERE world_id = $1"#,
            s.destination_world_id
        )
        .fetch_one(&s.state.pg)
        .await
        .expect("count")
    };
    let before: i64 = items_in_destination().await;

    revoke_collection_share_link_impl(&s.state, s.owner_id, false, share.id)
        .await
        .expect("revoked");

    copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        share.share_code,
        s.destination_world_id,
    )
    .await
    .expect_err("a revoked link must not copy");

    let after: i64 = items_in_destination().await;
    assert_eq!(before, after, "nothing may be left behind");
}

/// SC-008 / FR-019: copying a scene with a background adds an asset **row**
/// but no new `storage_path`. This is the assertion `dedupe.rs`'s whole
/// argument rests on.
#[tokio::test]
async fn copying_a_scene_shares_stored_bytes_rather_than_duplicating_them() {
    let s = source();
    let pg = &s.state.pg;

    let storage_path = format!("test-collections/{}.webp", Uuid::new_v4());
    {
        let asset_id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        // Lowercase hex SHA-256 or nothing: the table's check constraint
        // enforces the shape, so a short stand-in is rejected outright.
        sqlx::query!(
            "INSERT INTO canvas_image_assets (asset_id, world_id, scene_id, owner_user_id,
                 storage_path, original_format, width_px, height_px, byte_size, kind,
                 created_by, updated_by, created_at, updated_at, content_hash)
             VALUES ($1, $2, $3, $4, $5, 'webp', 1024, 768, 123456, $6, $4, $4, $7, $7, $8)",
            asset_id,
            s.world_id,
            s.scene_id,
            s.owner_id,
            storage_path,
            crate::db_types::CanvasImageAssetKindEnum::Background
                as crate::db_types::CanvasImageAssetKindEnum,
            now,
            "de".repeat(32),
        )
        .execute(pg)
        .await
        .expect("insert the background asset");

        sqlx::query!(
            "UPDATE scenes SET background_asset_id = $1,
                 background_image_path = '/canvas/background.webp'
             WHERE scene_id = $2",
            asset_id,
            s.scene_id
        )
        .execute(pg)
        .await
        .expect("attach the background");
    }

    let distinct_paths = async || {
        sqlx::query_scalar!(
            r#"SELECT count(DISTINCT storage_path) AS "count!" FROM canvas_image_assets"#
        )
        .fetch_one(pg)
        .await
        .expect("count distinct paths")
    };
    let distinct_paths_before: i64 = distinct_paths().await;

    let code = share_of(&s, &[("scene", s.scene_id)], "A place with a floor").await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let distinct_paths_after: i64 = distinct_paths().await;
    assert_eq!(
        distinct_paths_before, distinct_paths_after,
        "copying a scene must add no new stored object (SC-008)"
    );

    let rows_on_that_path: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM canvas_image_assets WHERE storage_path = $1"#,
        storage_path
    )
    .fetch_one(pg)
    .await
    .expect("count rows");
    assert_eq!(
        rows_on_that_path, 2,
        "a second row on the same path is exactly what dedupe.rs describes"
    );

    // SC-008a: the copied scene renders with its background.
    let copied_scene = receipt
        .created
        .iter()
        .find(|c| c.member_type == "scene")
        .expect("a scene was copied");
    let copied = sqlx::query!(
        "SELECT background_asset_id, background_image_path FROM scenes WHERE scene_id = $1",
        copied_scene.id
    )
    .fetch_one(pg)
    .await
    .expect("the copied scene");
    assert!(
        copied.background_asset_id.is_some(),
        "the copy has its own asset row"
    );
    assert!(
        copied.background_image_path.is_some(),
        "and its background path"
    );
}

/// SC-008a: walls and lighting come with the place.
#[tokio::test]
async fn a_copied_scene_brings_its_walls_and_lighting() {
    let s = source();
    {
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO walls (wall_id, scene_id, x1, y1, x2, y2, blocks_vision,
                 blocks_movement, created_by, updated_by, created_at, updated_at, door_state,
                 locked, secret)
             VALUES ($1, $2, 0.0, 0.0, 10.0, 0.0, true, true, $3, $3, $4, $4, 'none', false,
                 false)",
            Uuid::now_v7(),
            s.scene_id,
            s.owner_id,
            now,
        )
        .execute(&s.state.pg)
        .await
        .expect("a wall");

        sqlx::query!(
            "INSERT INTO light_sources (light_id, scene_id, x, y, radius, bright_radius,
                 intensity, casts_shadows, created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, 5.0, 5.0, 30.0, 15.0, 0.8, true, $3, $3, $4, $4)",
            Uuid::now_v7(),
            s.scene_id,
            s.owner_id,
            now,
        )
        .execute(&s.state.pg)
        .await
        .expect("a light");
    }

    let code = share_of(&s, &[("scene", s.scene_id)], "A lit, walled room").await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let copied_scene = receipt
        .created
        .iter()
        .find(|c| c.member_type == "scene")
        .expect("a scene");

    let wall_count: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM walls WHERE scene_id = $1"#,
        copied_scene.id
    )
    .fetch_one(&s.state.pg)
    .await
    .expect("walls");
    let light_count: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM light_sources WHERE scene_id = $1"#,
        copied_scene.id
    )
    .fetch_one(&s.state.pg)
    .await
    .expect("lights");

    assert_eq!(wall_count, 1, "walls come with the place (SC-008a)");
    assert_eq!(light_count, 1, "lighting comes with the place (SC-008a)");
}

/// Tokens are a game in progress, not a place. They stay behind, and the
/// recipient is told rather than left to notice.
#[tokio::test]
async fn tokens_stay_behind_and_the_omission_is_declared() {
    let s = source();
    {
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO tokens (token_id, scene_id, x, y, rotation, scale, owner_user_id,
                 is_primary, token_type, created_at, updated_at)
             VALUES ($1, $2, 1.0, 1.0, 0.0, 1.0, $3, false, 'npc', $4, $4)",
            Uuid::now_v7(),
            s.scene_id,
            s.owner_id,
            now,
        )
        .execute(&s.state.pg)
        .await
        .expect("a token");
    }

    let code = share_of(&s, &[("scene", s.scene_id)], "A room mid-game").await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let copied_scene = receipt
        .created
        .iter()
        .find(|c| c.member_type == "scene")
        .expect("a scene");

    let token_count: i64 = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM tokens WHERE scene_id = $1"#,
        copied_scene.id
    )
    .fetch_one(&s.state.pg)
    .await
    .expect("tokens");
    assert_eq!(token_count, 0, "tokens are not part of the place");

    // The note has to say they were *not* copied, not merely mention tokens.
    //
    // T052's mutation pass caught this: `contains("token")` was satisfied by a
    // note reading "brought its 3 tokens along", which declares the opposite of
    // what happened. The behaviour assertion above still failed on the real
    // mutation, so the test was never wrong — but half of it was measuring
    // nothing, and a declared loss that declares an arrival is exactly the
    // failure FR-015 exists to prevent.
    assert!(
        receipt
            .fidelity_notes
            .iter()
            .any(|n| n.contains("token") && n.contains("not copied")),
        "the omission must be declared as an omission: {:?}",
        receipt.fidelity_notes
    );
}

/// Spec 046 (tasks Phase 7): what an ability or item is as an attack — reach,
/// ranges, line of sight, action and legendary cost, multiattack — travels
/// with a collection copy and a personal export, like every other field.
///
/// Phase 6 added the columns and claimed the copy carried them; it did not,
/// because every copy inserts from a named list of fields. A multiattack's
/// parts point at the copies made alongside, and a part that was not in the
/// collection is dropped rather than left naming an ability in another world.
#[tokio::test]
async fn attack_fields_travel_with_a_copy_and_an_export() {
    let s = source();
    let pg = &s.state.pg;
    // A second ability for the multiattack, and one left out of the collection.
    let claw = insert_test_ability(&mut test_db(), s.world_id, s.owner_id);
    let outsider = insert_test_ability(&mut test_db(), s.world_id, s.owner_id);
    sqlx::query!(
        "UPDATE world_abilities SET name = 'Claw' WHERE id = $1",
        claw
    )
    .execute(pg)
    .await
    .expect("name");
    sqlx::query!(
        "UPDATE world_abilities SET reach = 10.0, range_normal = 30.0, range_long = 120.0,
             needs_line_of_sight = false, action_cost = 'bonus_action', legendary_cost = 2,
             multiattack = $1
         WHERE id = $2",
        &[claw, outsider][..],
        s.ability_id
    )
    .execute(pg)
    .await
    .expect("the ability as an attack");
    sqlx::query!(
        "UPDATE world_items SET reach = 5.0, needs_line_of_sight = false,
             action_cost = 'reaction', multiattack = $1, properties = ARRAY['two_handed']
         WHERE id = $2",
        &[s.ability_id][..],
        s.item_id
    )
    .execute(pg)
    .await
    .expect("the item as an attack");

    let code = share_of(
        &s,
        &[
            ("ability", s.ability_id),
            ("ability", claw),
            ("item", s.item_id),
        ],
        "Attacks",
    )
    .await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let copied = |member_type: &str, name: &str| {
        receipt
            .created
            .iter()
            .find(|c| c.member_type == member_type && c.name == name)
            .unwrap_or_else(|| panic!("{member_type} {name} arrived: {receipt:?}"))
            .id
    };
    let ability_copy = copied("ability", "Test Ability");
    let claw_copy = copied("ability", "Claw");
    let item_copy = copied("item", "Test Item");

    let ability = sqlx::query!(
        r#"SELECT reach, range_normal, range_long, needs_line_of_sight, action_cost,
                  legendary_cost, multiattack AS "multiattack: Vec<Option<Uuid>>"
           FROM world_abilities WHERE id = $1"#,
        ability_copy
    )
    .fetch_one(pg)
    .await
    .expect("the copy");
    assert_eq!(ability.reach, Some(10.0));
    assert_eq!(ability.range_normal, Some(30.0));
    assert_eq!(ability.range_long, Some(120.0));
    assert!(!ability.needs_line_of_sight);
    assert_eq!(ability.action_cost, "bonus_action");
    assert_eq!(ability.legendary_cost, 2);
    assert_eq!(
        ability.multiattack,
        vec![Some(claw_copy)],
        "the part that came along points at its copy; the one that did not is dropped"
    );

    let item = sqlx::query!(
        r#"SELECT reach, needs_line_of_sight, action_cost,
                  multiattack AS "multiattack: Vec<Option<Uuid>>",
                  properties AS "properties: Vec<Option<String>>"
           FROM world_items WHERE id = $1"#,
        item_copy
    )
    .fetch_one(pg)
    .await
    .expect("the copy");
    assert_eq!(item.reach, Some(5.0));
    assert!(!item.needs_line_of_sight);
    assert_eq!(item.action_cost, "reaction");
    assert_eq!(item.multiattack, vec![Some(ability_copy)]);
    assert_eq!(item.properties, vec![Some("two_handed".to_string())]);

    // A personal export says the same of the originals. `load_content_sync`
    // is area A's and has no sqlx twin yet, so it runs on a Diesel connection.
    let mut conn = s.state.db_pool.get().expect("connection");
    let exported =
        crate::users::export_content::load_content_sync(&mut conn, s.owner_id).expect("export");
    let ability = exported
        .abilities
        .iter()
        .find(|a| a.id == s.ability_id)
        .expect("exported ability");
    assert_eq!(ability.attack.reach, Some(10.0));
    assert_eq!(ability.attack.range_long, Some(120.0));
    assert!(!ability.attack.needs_line_of_sight);
    assert_eq!(ability.attack.action_cost, "bonus_action");
    assert_eq!(ability.attack.multiattack, vec![claw, outsider]);
    let item = exported
        .items
        .iter()
        .find(|i| i.id == s.item_id)
        .expect("exported item");
    assert_eq!(item.attack.reach, Some(5.0));
    assert_eq!(item.attack.properties, ["two_handed"]);
    assert_eq!(item.attack.action_cost, "reaction");
}

/// Owner decision 2026-09-15: an NPC's visibility to players travels with a
/// copy and an export, in both directions. A hidden NPC must not arrive shown,
/// and one its Game Master showed must not arrive hidden.
#[tokio::test]
async fn an_npcs_visibility_to_players_travels_with_a_copy_and_an_export() {
    let s = source();
    let shown = insert_test_actor(&mut test_db(), s.world_id, s.scene_id, s.owner_id);
    sqlx::query!(
        "UPDATE world_actors SET label = 'Shown NPC', visible_to_players = true WHERE id = $1",
        shown
    )
    .execute(&s.state.pg)
    .await
    .expect("show it");

    let code = share_of(&s, &[("actor", s.actor_id), ("actor", shown)], "Visibility").await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let visible_copy = async |name: &str| -> bool {
        let id = receipt
            .created
            .iter()
            .find(|c| c.member_type == "actor" && c.name == name)
            .unwrap_or_else(|| panic!("actor {name} arrived: {receipt:?}"))
            .id;
        sqlx::query_scalar!(
            "SELECT visible_to_players FROM world_actors WHERE id = $1",
            id
        )
        .fetch_one(&s.state.pg)
        .await
        .expect("the copy")
    };
    assert!(
        !visible_copy("Test Actor").await,
        "a hidden NPC arrives hidden"
    );
    assert!(visible_copy("Shown NPC").await, "a shown NPC arrives shown");

    // `load_content_sync` is area A's and has no sqlx twin yet (spec 109).
    let mut conn = s.state.db_pool.get().expect("connection");
    let exported =
        crate::users::export_content::load_content_sync(&mut conn, s.owner_id).expect("export");
    let flag = |id: Uuid| {
        exported
            .actors
            .iter()
            .find(|a| a.id == id)
            .expect("exported actor")
            .visible_to_players
    };
    assert!(
        !flag(s.actor_id),
        "the export says the hidden NPC is hidden"
    );
    assert!(flag(shown), "the export says the shown NPC is shown");
}

/// Spec 046 FR-016: a unique NPC's tokens place linked. That is only true of a
/// copy if the copy is still unique, so the flag travels with a collection copy
/// and the personal export, in both directions: a copied Boblin places linked,
/// and a copied goblin still places as copies.
#[tokio::test]
async fn an_npcs_uniqueness_travels_with_a_copy_and_an_export() {
    let s = source();
    let boblin = insert_test_actor(&mut test_db(), s.world_id, s.scene_id, s.owner_id);
    sqlx::query!(
        "UPDATE world_actors SET label = 'Boblin the goblin', is_unique = true WHERE id = $1",
        boblin
    )
    .execute(&s.state.pg)
    .await
    .expect("make it unique");

    let code = share_of(
        &s,
        &[("actor", s.actor_id), ("actor", boblin)],
        "Uniqueness",
    )
    .await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let unique_copy = async |name: &str| -> bool {
        let id = receipt
            .created
            .iter()
            .find(|c| c.member_type == "actor" && c.name == name)
            .unwrap_or_else(|| panic!("actor {name} arrived: {receipt:?}"))
            .id;
        sqlx::query_scalar!("SELECT is_unique FROM world_actors WHERE id = $1", id)
            .fetch_one(&s.state.pg)
            .await
            .expect("the copy")
    };
    assert!(
        unique_copy("Boblin the goblin").await,
        "a unique NPC arrives unique"
    );
    assert!(
        !unique_copy("Test Actor").await,
        "an ordinary NPC arrives ordinary"
    );

    // `load_content_sync` is area A's and has no sqlx twin yet (spec 109).
    let mut conn = s.state.db_pool.get().expect("connection");
    let exported =
        crate::users::export_content::load_content_sync(&mut conn, s.owner_id).expect("export");
    let flag = |id: Uuid| {
        exported
            .actors
            .iter()
            .find(|a| a.id == id)
            .expect("exported actor")
            .is_unique
    };
    assert!(flag(boblin), "the export says Boblin is unique");
    assert!(!flag(s.actor_id), "the export says the ordinary NPC is not");
}

/// The source actor knows the source ability, under `snapshot`.
async fn know_ability(s: &Source, snapshot: &str) {
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actor_abilities (id, actor_id, ability_id, ability_name_snapshot,
             created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $5)",
        Uuid::now_v7(),
        s.actor_id,
        s.ability_id,
        snapshot,
        now,
    )
    .execute(&s.state.pg)
    .await
    .expect("the actor knows the ability");
}
