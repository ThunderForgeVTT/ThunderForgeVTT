use super::*;
use crate::publishing::an_agreement;

/// FR-018: an actor's imagery and an item's icon travel with the copy.
///
/// Both are bare object-storage identifiers with no world scoping, so the copy
/// points at the same bytes. Asserted as *the same* asset id rather than
/// merely a present one — a copy that uploaded its own duplicate would satisfy
/// "the picture is there" and quietly double the stored bytes.
#[tokio::test]
async fn a_copy_carries_its_imagery_and_shares_the_stored_bytes() {
    let s = source();
    let portrait = Uuid::now_v7();
    let icon = Uuid::now_v7();
    {
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_actor_images (id, actor_id, role, asset_id, created_by,
                 updated_by, created_at, updated_at)
             VALUES ($1, $2, 'portrait', $3, $4, $4, $5, $5)",
            Uuid::now_v7(),
            s.actor_id,
            portrait,
            s.owner_id,
            now,
        )
        .execute(&s.state.pg)
        .await
        .expect("a portrait");
        sqlx::query!(
            "UPDATE world_items SET icon_asset_id = $1 WHERE id = $2",
            icon,
            s.item_id
        )
        .execute(&s.state.pg)
        .await
        .expect("an icon");
    }

    let code = share_of(
        &s,
        &[
            ("scene", s.scene_id),
            ("actor", s.actor_id),
            ("item", s.item_id),
        ],
        "A collection with pictures",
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
        .expect("an actor");
    let copied_item = receipt
        .created
        .iter()
        .find(|c| c.member_type == "item")
        .expect("an item");

    let carried: Vec<(String, Uuid)> = sqlx::query!(
        "SELECT role, asset_id FROM world_actor_images WHERE actor_id = $1",
        copied_actor.id
    )
    .fetch_all(&s.state.pg)
    .await
    .expect("the copy's imagery")
    .into_iter()
    .map(|row| (row.role, row.asset_id))
    .collect();
    assert_eq!(
        carried,
        vec![("portrait".to_string(), portrait)],
        "the portrait must travel, pointing at the same stored object"
    );

    let carried_icon: Option<Uuid> = sqlx::query_scalar!(
        "SELECT icon_asset_id FROM world_items WHERE id = $1",
        copied_item.id
    )
    .fetch_one(&s.state.pg)
    .await
    .expect("the copy's icon");
    assert_eq!(
        carried_icon,
        Some(icon),
        "the icon must travel, pointing at the same stored object"
    );

    assert!(
        !receipt
            .fidelity_notes
            .iter()
            .any(|n| n.contains("icon") || n.contains("portrait")),
        "nothing is lost any more, so nothing should be declared lost: {:?}",
        receipt.fidelity_notes
    );
}

/// FR-015a: a displaced actor lands in the destination world's active scene.
#[tokio::test]
async fn a_displaced_actor_lands_in_the_destination_worlds_active_scene() {
    let s = source();
    // A second scene, made active. The world already has one from `source()`,
    // so "the active scene" and "whichever comes first" are different answers
    // — which is the whole point of the requirement.
    let active_scene = {
        let scene = insert_test_scene_named(
            &mut test_db(),
            s.destination_world_id,
            s.recipient_id,
            "The scene they are looking at",
        );
        sqlx::query!(
            "UPDATE worlds SET active_scene_id = $1 WHERE id = $2",
            scene,
            s.destination_world_id
        )
        .execute(&s.state.pg)
        .await
        .expect("launch it");
        scene
    };

    // The actor's own scene is deliberately not in the collection.
    let code = share_of(&s, &[("actor", s.actor_id)], "An actor with no place").await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");

    let copied = receipt
        .created
        .iter()
        .find(|c| c.member_type == "actor")
        .expect("an actor");

    let landed: Uuid =
        sqlx::query_scalar!("SELECT scene_id FROM world_actors WHERE id = $1", copied.id)
            .fetch_one(&s.state.pg)
            .await
            .expect("its scene");
    assert_eq!(
        landed, active_scene,
        "FR-015a: a displaced actor lands in the world's current scene"
    );
    assert!(
        receipt
            .fidelity_notes
            .iter()
            .any(|n| n.contains("current scene")),
        "the displacement must still be declared: {:?}",
        receipt.fidelity_notes
    );
}

/// FR-010a: an owner can find their collection's link again; a stranger cannot.
#[tokio::test]
async fn an_owner_can_retrieve_their_own_share_link_and_a_stranger_cannot() {
    use crate::graphql::mutations_collection_shares::collection_share_link_impl;

    let s = source();
    let collection = create_collection_impl(
        &s.state,
        s.owner_id,
        false,
        CreateCollectionInput {
            world_id: s.world_id,
            name: "Findable again".to_string(),
            description: None,
        },
    )
    .await
    .expect("created");

    // Before sharing there is nothing to find, and that is not an error.
    assert!(
        collection_share_link_impl(&s.state, s.owner_id, false, collection.id)
            .await
            .expect("no error")
            .is_none(),
        "an unshared collection has no link"
    );

    add_collection_member_impl(
        &s.state,
        s.owner_id,
        false,
        AddCollectionMemberInput {
            collection_id: collection.id,
            member_type: "lore".to_string(),
            member_id: s.lore_id,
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

    let found = collection_share_link_impl(&s.state, s.owner_id, false, collection.id)
        .await
        .expect("no error")
        .expect("the owner finds their own link");
    assert_eq!(found.share_code, share.share_code);

    // FR-020: nobody else learns anything, including that it exists.
    let refused = collection_share_link_impl(&s.state, s.recipient_id, false, collection.id).await;
    assert!(refused.is_err(), "a stranger must not read the link");

    // And a revoked link stops being the active one.
    crate::graphql::mutations_collection_shares::revoke_collection_share_link_impl(
        &s.state, s.owner_id, false, share.id,
    )
    .await
    .expect("revoked");
    assert!(
        collection_share_link_impl(&s.state, s.owner_id, false, collection.id)
            .await
            .expect("no error")
            .is_none(),
        "a revoked link is not an active link"
    );
}

/// Spec 044 B9 (T090): each image's hero spec travels with the copy, the copy
/// then owns its own, and a personal export carries it too.
///
/// The spec is asserted by value on both rows after the copy's look is
/// rebuilt: a copy that pointed at the original's row, or an update that
/// matched on the asset id both rows share, would change the original too.
#[tokio::test]
async fn a_copy_carries_each_images_hero_spec_and_then_owns_its_own() {
    use crate::graphql::mutations_actor_images::{ROLE_PORTRAIT, upload_actor_image_impl};
    let s = source();
    let asset = Uuid::now_v7();
    let spec = serde_json::json!({ "name": "Sir Pip", "headgear": "helm", "prop": "sword" });
    {
        let now = chrono::Utc::now().naive_utc();
        for role in ["portrait", "token"] {
            sqlx::query!(
                "INSERT INTO world_actor_images (id, actor_id, role, asset_id, hero_spec,
                     created_by, updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $7)",
                Uuid::now_v7(),
                s.actor_id,
                role,
                asset,
                spec.clone(),
                s.owner_id,
                now,
            )
            .execute(&s.state.pg)
            .await
            .expect("a built image");
        }
    }

    let code = share_of(&s, &[("actor", s.actor_id)], "A built hero").await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");
    let copy_id = receipt
        .created
        .iter()
        .find(|c| c.member_type == "actor")
        .expect("an actor")
        .id;

    let specs_of = async |actor_id: Uuid| -> Vec<(String, Option<serde_json::Value>)> {
        sqlx::query!(
            "SELECT role, hero_spec FROM world_actor_images WHERE actor_id = $1 ORDER BY role ASC",
            actor_id
        )
        .fetch_all(&s.state.pg)
        .await
        .expect("imagery")
        .into_iter()
        .map(|row| (row.role, row.hero_spec))
        .collect()
    };
    let both = |value: &serde_json::Value| {
        vec![
            ("portrait".to_string(), Some(value.clone())),
            ("token".to_string(), Some(value.clone())),
        ]
    };
    assert_eq!(
        specs_of(copy_id).await,
        both(&spec),
        "every role's spec travels"
    );

    // The recipient rebuilds the copy's portrait in their own world.
    let rebuilt = serde_json::json!({ "name": "Sir Pip", "headgear": "wizard" });
    upload_actor_image_impl(
        &s.state,
        s.recipient_id,
        false,
        copy_id,
        ROLE_PORTRAIT.to_string(),
        crate::test_support::tiny_png_bytes(),
        Some(rebuilt.clone()),
    )
    .await
    .expect("the recipient may change their copy's look");

    assert_eq!(
        specs_of(copy_id).await,
        vec![
            ("portrait".to_string(), Some(rebuilt)),
            ("token".to_string(), Some(spec.clone())),
        ]
    );
    assert_eq!(
        specs_of(s.actor_id).await,
        both(&spec),
        "the original is untouched"
    );

    // FR-040: the personal export carries it. `load_content_sync` is area
    // A's and has no sqlx twin yet, so it runs on a Diesel connection (spec 109).
    let mut conn = s.state.db_pool.get().expect("connection");
    let exported =
        crate::users::export_content::load_content_sync(&mut conn, s.owner_id).expect("export");
    let actor = exported
        .actors
        .iter()
        .find(|a| a.id == s.actor_id)
        .expect("exported actor");
    assert_eq!(actor.images.len(), 2);
    for image in &actor.images {
        assert_eq!(
            image.hero_spec.as_ref(),
            Some(&spec),
            "{} carries its spec",
            image.role
        );
    }
}
