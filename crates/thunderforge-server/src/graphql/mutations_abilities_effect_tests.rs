use super::*;
use crate::test_support::pg::*;
use crate::test_support::test_app_state;

fn ability_input(world_id: Uuid, name: &str) -> CreateAbilityInput {
    CreateAbilityInput {
        world_id,
        name: name.to_string(),
        description: None,
        classification: "spell".to_string(),
        grade: None,
        gm_only: None,
    }
}

fn effect_input(formula: &str, target: &str) -> AbilityEffectInput {
    AbilityEffectInput {
        effect_type: AbilityEffectType::Damage,
        formula: formula.to_string(),
        target: target.to_string(),
        trigger_kind: None,
        sort_order: None,
    }
}

/// FR-018: an empty/whitespace-only formula errors before any write.
#[tokio::test]
async fn add_ability_effect_rejects_empty_formula() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let ability = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Bolt"))
        .await
        .unwrap();

    let err = add_ability_effect_impl(
        &state,
        owner_id,
        false,
        ability.id,
        effect_input("   ", "Hit Points"),
    )
    .await
    .expect_err("a whitespace-only formula must be rejected");
    assert!(err.message.contains("must not be empty"));

    // A formula with no alphanumeric content is also structurally invalid.
    let err = add_ability_effect_impl(
        &state,
        owner_id,
        false,
        ability.id,
        effect_input("+++", "Hit Points"),
    )
    .await
    .expect_err("a formula with no letters or digits must be rejected");
    assert!(err.message.contains("at least one letter or digit"));

    // Nothing was persisted by either rejection.
    assert!(
        load_ability_effects(&state, ability.id)
            .await
            .unwrap()
            .is_empty(),
        "a rejected effect must not be written"
    );

    // An empty target is rejected too.
    add_ability_effect_impl(
        &state,
        owner_id,
        false,
        ability.id,
        effect_input("3d6", "  "),
    )
    .await
    .expect_err("an empty target must be rejected");
}

/// FR-017: effects are independent — editing or removing one leaves the
/// others untouched.
#[tokio::test]
async fn ability_can_carry_multiple_effects() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let ability = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Fireball"))
        .await
        .unwrap();

    let mut first = effect_input("3d6", "Hit Points");
    first.sort_order = Some(0);
    let first = add_ability_effect_impl(&state, owner_id, false, ability.id, first)
        .await
        .unwrap();

    let mut second = effect_input("1d20 + STAT", "Attack Roll");
    second.effect_type = AbilityEffectType::AttackRoll;
    second.sort_order = Some(1);
    let second = add_ability_effect_impl(&state, owner_id, false, ability.id, second)
        .await
        .unwrap();

    assert_eq!(
        load_ability_effects(&state, ability.id)
            .await
            .unwrap()
            .len(),
        2
    );

    // Editing the first must not disturb the second.
    let mut edited = effect_input("4d6", "Hit Points");
    edited.sort_order = Some(0);
    update_ability_effect_impl(&state, owner_id, false, first.id, edited)
        .await
        .unwrap();

    let reloaded = load_ability_effects(&state, ability.id).await.unwrap();
    assert_eq!(reloaded.len(), 2);
    let untouched = reloaded.iter().find(|e| e.id == second.id).unwrap();
    assert_eq!(untouched.formula, "1d20 + STAT");
    assert_eq!(untouched.target, "Attack Roll");

    // Removing one leaves the other.
    assert!(
        remove_ability_effect_impl(&state, owner_id, false, first.id)
            .await
            .unwrap()
    );
    let remaining = load_ability_effects(&state, ability.id).await.unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, second.id);
}

/// FR-019: effects are inert authored data. Nothing here resolves, rolls,
/// or evaluates a formula — it round-trips byte-for-byte, including
/// notation this spec deliberately does not understand.
#[tokio::test]
async fn ability_effect_formula_is_not_evaluated() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let ability = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Odd"))
        .await
        .unwrap();

    // Ruleset-specific notation this spec has no opinion about.
    let exotic = "2d8kh1 + PROF - resistance(fire)";
    let created = add_ability_effect_impl(
        &state,
        owner_id,
        false,
        ability.id,
        effect_input(exotic, "Mana"),
    )
    .await
    .expect("structurally valid notation must be accepted as-authored");

    assert_eq!(
        created.formula, exotic,
        "the formula must be stored verbatim"
    );
    assert_eq!(
        created.target, "Mana",
        "a target naming a resource this system lacks is still accepted"
    );

    let reloaded = load_ability_effects(&state, ability.id).await.unwrap();
    assert_eq!(
        reloaded[0].formula, exotic,
        "and it must round-trip unchanged"
    );
    // FR-020: trigger_kind is scaffolded but nothing sets or evaluates it.
    assert_eq!(reloaded[0].trigger_kind, None);
}

/// Effect edits require Editor on the parent ability, not on the effect
/// row — a Viewer must not be able to rewrite an ability's mechanics.
#[tokio::test]
async fn effect_edits_require_editor_on_the_parent_ability() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let member_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    insert_test_world_member(&mut conn, world_id, member_id, "Player");

    let ability = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Ward"))
        .await
        .unwrap();

    add_ability_effect_impl(
        &state,
        member_id,
        false,
        ability.id,
        effect_input("2d6", "Hit Points"),
    )
    .await
    .expect_err("a Viewer must not add effects");
}

/// FR-031: deleting an ability must not be blocked by lore linking to it;
/// the link row survives with a null FK and renders unresolved.
#[tokio::test]
async fn deleting_an_ability_nulls_referencing_lore_links_instead_of_blocking() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);

    let ability = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Linked"))
        .await
        .unwrap();

    let entry_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_entries (id, world_id, title, slug, content, created_by)
         VALUES ($1, $2, 'Source Entry', $3, 'Refers to [[Linked]].', $4)",
        entry_id,
        world_id,
        format!("source-{}", entry_id.simple()),
        owner_id,
    )
    .execute(&state.pg)
    .await
    .expect("insert lore entry");
    let link_id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO world_lore_links
             (id, source_lore_entry_id, raw_title, target_kind, target_ability_id)
         VALUES ($1, $2, 'Linked', 'ability', $3)",
        link_id,
        entry_id,
        ability.id,
    )
    .execute(&state.pg)
    .await
    .expect("insert lore link");

    assert!(
        delete_ability_impl(&state, owner_id, false, ability.id)
            .await
            .unwrap(),
        "deletion must not be blocked by an inbound lore link"
    );

    let link = sqlx::query!(
        "SELECT id, target_ability_id FROM world_lore_links WHERE id = $1",
        link_id
    )
    .fetch_one(&state.pg)
    .await
    .expect("the link row must survive");
    let (surviving, target) = (link.id, link.target_ability_id);
    assert_eq!(surviving, link_id);
    assert_eq!(target, None, "its FK is nulled, so it renders unresolved");

    // The source entry itself is untouched.
    let title: String = sqlx::query_scalar!(
        "SELECT title FROM world_lore_entries WHERE id = $1",
        entry_id
    )
    .fetch_one(&state.pg)
    .await
    .expect("source entry must be untouched");
    assert_eq!(title, "Source Entry");
}

/// A formula saved on an ability's effect is held to the length rolling
/// holds it to, before anything is written: `addAbilityEffect` and
/// `updateAbilityEffect`, and their MCP tools, which call these resolvers.
#[tokio::test]
async fn an_overlong_ability_effect_formula_is_refused_on_add_and_update() {
    crate::test_support::load_dotenv();
    let state = test_app_state();
    let mut conn = test_db();
    let owner_id = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, owner_id);
    let ability = create_ability_impl(&state, owner_id, false, ability_input(world_id, "Bolt"))
        .await
        .unwrap();
    // Exactly `thunderforge_dice::MAX_FORMULA_LEN` characters, and one more.
    let at_limit = format!("1d20{}", "+1".repeat(498));
    assert_eq!(at_limit.chars().count(), thunderforge_dice::MAX_FORMULA_LEN);
    let over = format!("{at_limit}1");

    let err = add_ability_effect_impl(
        &state,
        owner_id,
        false,
        ability.id,
        effect_input(&over, "Hit Points"),
    )
    .await
    .expect_err("an overlong formula is refused");
    assert_eq!(err.message, "formula is longer than 1000 characters");
    assert!(
        load_ability_effects(&state, ability.id)
            .await
            .unwrap()
            .is_empty()
    );

    let kept = add_ability_effect_impl(
        &state,
        owner_id,
        false,
        ability.id,
        effect_input(&at_limit, "Hit Points"),
    )
    .await
    .expect("a formula at the limit is saved");
    let err = update_ability_effect_impl(
        &state,
        owner_id,
        false,
        kept.id,
        effect_input(&over, "Hit Points"),
    )
    .await
    .expect_err("an overlong formula is refused");
    assert_eq!(err.message, "formula is longer than 1000 characters");
    let effects = load_ability_effects(&state, ability.id).await.unwrap();
    assert_eq!(effects.len(), 1);
    assert_eq!(
        effects[0].formula, at_limit,
        "the stored formula is unchanged"
    );
}
