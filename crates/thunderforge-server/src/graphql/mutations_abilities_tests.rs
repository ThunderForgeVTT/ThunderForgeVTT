use super::*;
use crate::test_support::pg::*;
use crate::test_support::test_app_state;

fn create_input(world_id: Uuid, name: &str) -> CreateAbilityInput {
    CreateAbilityInput {
        world_id,
        name: name.to_string(),
        description: None,
        classification: "spell".to_string(),
        grade: None,
        gm_only: None,
    }
}

/// FR-002: only the DM may create.
#[tokio::test]
async fn only_dm_can_create_ability() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let player_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    insert_test_world_member(&mut conn, world_id, player_id, "Player");

    let err = create_ability_impl(&state, player_id, false, create_input(world_id, "Nope"))
        .await
        .expect_err("a Player must not create abilities");
    assert!(err.message.contains("Only the DM"));

    let created = create_ability_impl(&state, owner_id, false, create_input(world_id, "Fireball"))
        .await
        .expect("the world owner may create");
    assert_eq!(created.name, "Fireball");
    assert!(!created.gm_only, "abilities default to visible (FR-024a)");
}

/// FR-006: duplicate names are permitted within a world.
#[tokio::test]
async fn ability_names_may_collide() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let a = create_ability_impl(&state, owner_id, false, create_input(world_id, "Fireball"))
        .await
        .expect("first insert");
    let b = create_ability_impl(&state, owner_id, false, create_input(world_id, "Fireball"))
        .await
        .expect("a duplicate name must be permitted (FR-006)");
    assert_ne!(a.id, b.id);
    assert_eq!(a.name, b.name);
}

/// research.md §3 defect 1: `updateItem` cannot clear a description because
/// `description.or(existing)` treats null as "unchanged". The ability
/// version must not inherit that.
#[tokio::test]
async fn update_ability_can_clear_description() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let mut input = create_input(world_id, "Fireball");
    input.description = Some("A ball of fire.".to_string());
    let created = create_ability_impl(&state, owner_id, false, input)
        .await
        .unwrap();
    assert!(created.description.is_some());

    // Omitting the field leaves it untouched...
    let untouched = update_ability_impl(
        &state,
        owner_id,
        false,
        UpdateAbilityInput {
            ability_id: created.id,
            name: Some("Fireball II".to_string()),
            description: None,
            classification: None,
            grade: None,
            clear_description: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        untouched.description.as_deref(),
        Some("A ball of fire."),
        "an omitted description must not be silently cleared"
    );

    // ...and the explicit flag actually clears it.
    let cleared = update_ability_impl(
        &state,
        owner_id,
        false,
        UpdateAbilityInput {
            ability_id: created.id,
            name: None,
            description: None,
            classification: None,
            grade: None,
            clear_description: Some(true),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        cleared.description, None,
        "clear_description must actually clear it — the item version cannot"
    );
}

/// FR-024c: visibility is DM-only. An ability-level Owner is not enough,
/// which is the whole reason this is a separate mutation.
#[tokio::test]
async fn only_dm_can_set_gm_only() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let member_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    insert_test_world_member(&mut conn, world_id, member_id, "Player");

    let ability = create_ability_impl(&state, owner_id, false, create_input(world_id, "Secret"))
        .await
        .unwrap();

    // Grant the member Owner-level permission on the ability itself.
    sqlx::query!(
        "INSERT INTO world_ability_permissions (id, ability_id, user_id, level)
         VALUES ($1, $2, $3, 'Owner')",
        Uuid::now_v7(),
        ability.id,
        member_id,
    )
    .execute(&state.pg)
    .await
    .unwrap();

    let err = set_ability_gm_only_impl(&state, member_id, false, ability.id, true)
        .await
        .expect_err("ability-level Owner must NOT be able to change visibility");
    assert!(err.message.contains("Only the DM"));

    let hidden = set_ability_gm_only_impl(&state, owner_id, false, ability.id, true)
        .await
        .expect("the DM may hide it");
    assert!(hidden.gm_only);

    let shown = set_ability_gm_only_impl(&state, owner_id, false, ability.id, false)
        .await
        .expect("the DM may reveal it again");
    assert!(!shown.gm_only, "unhiding must be possible (US5 scenario 3)");
}
