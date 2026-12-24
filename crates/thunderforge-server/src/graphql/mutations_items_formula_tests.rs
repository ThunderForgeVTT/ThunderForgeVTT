//! A formula saved on an item's effect is held to the length rolling holds
//! it to (`thunderforge_dice::check_formula_length`), before anything is
//! written: `addItemEffect` and `updateItemEffect`, and the MCP tools of the
//! same names, which call these resolvers.

use super::*;
use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
use crate::test_support::test_app_state;

/// Exactly `thunderforge_dice::MAX_FORMULA_LEN` characters.
fn at_the_limit() -> String {
    format!("1d20{}", "+1".repeat(498))
}

fn effect(formula: String) -> ItemEffectInput {
    ItemEffectInput {
        effect_type: ItemEffectType::Damage,
        formula,
        target: "Hit Points".to_string(),
        trigger_kind: None,
        sort_order: None,
    }
}

async fn an_item(state: &AppState, owner_id: Uuid, world_id: Uuid) -> WorldItem {
    create_item_impl(
        state,
        owner_id,
        false,
        CreateItemInput {
            world_id,
            name: "Longsword".to_string(),
            description: None,
        },
    )
    .await
    .expect("DM should create item")
}

#[tokio::test]
async fn an_overlong_item_effect_formula_is_refused_on_add_and_update() {
    let state = test_app_state();
    let mut db = test_db();
    let owner_id = insert_test_user(&mut db);
    let world_id = insert_test_world(&mut db, owner_id);
    let item = an_item(&state, owner_id, world_id).await;
    assert_eq!(
        at_the_limit().chars().count(),
        thunderforge_dice::MAX_FORMULA_LEN
    );
    let over = format!("{}1", at_the_limit());

    let err = add_item_effect_impl(&state, owner_id, false, item.id, effect(over.clone()))
        .await
        .expect_err("an overlong formula is refused");
    assert_eq!(err.message, "formula is longer than 1000 characters");
    assert!(load_item_effects(&state, item.id).await.unwrap().is_empty());

    let kept = add_item_effect_impl(&state, owner_id, false, item.id, effect(at_the_limit()))
        .await
        .expect("a formula at the limit is saved");
    let err = update_item_effect_impl(&state, owner_id, false, kept.id, effect(over))
        .await
        .expect_err("an overlong formula is refused");
    assert_eq!(err.message, "formula is longer than 1000 characters");
    let effects = load_item_effects(&state, item.id).await.unwrap();
    assert_eq!(effects.len(), 1);
    assert_eq!(
        effects[0].formula,
        at_the_limit(),
        "the stored formula is unchanged"
    );
}
