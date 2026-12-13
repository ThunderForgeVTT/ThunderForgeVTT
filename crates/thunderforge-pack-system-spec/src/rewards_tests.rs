//! Spec 106 R6: a rewards block points at numbers the pack declares.

use super::*;
use serde_json::json;

fn manifest(rewards: serde_json::Value) -> serde_json::Value {
    json!({
        "data_types": {
            "resource_data": { "properties": {
                "coins": { "type": "object", "properties": {
                    "gp": { "type": "integer", "min": 0 }
                }},
                "name": { "type": "string" }
            }},
            "trait_data": { "properties": {
                "experience": { "type": "integer", "min": 0 }
            }}
        },
        "rewards": rewards
    })
}

#[test]
fn a_block_naming_declared_numbers_is_accepted() {
    let m = manifest(json!({
        "currency": [{ "id": "gp", "label": "Gold pieces", "short": "gp",
                       "slot": "resourceData", "path": "coins.gp" }],
        "advancement": [{ "id": "xp", "label": "Experience", "slot": "traitData",
                          "path": "experience" }]
    }));
    validate_rewards_content(&m).expect("valid");
    let rewards: SystemRewards = serde_json::from_value(m["rewards"].clone()).unwrap();
    assert_eq!(
        rewards.unit("xp").map(|(k, _)| k),
        Some(RewardUnitKind::Advancement)
    );
    assert_eq!(
        rewards.unit("gp").map(|(_, u)| u.path.as_str()),
        Some("coins.gp")
    );
    assert!(rewards.unit("pp").is_none());
}

#[test]
fn no_block_is_fine() {
    validate_rewards_content(&json!({ "data_types": {} })).expect("absent is valid");
}

#[test]
fn an_undeclared_path_a_text_field_and_a_twice_used_id_are_refused() {
    let unknown = manifest(json!({ "currency": [
        { "id": "gp", "label": "Gold", "slot": "resourceData", "path": "coins.pp" }
    ]}));
    assert!(
        validate_rewards_content(&unknown)
            .unwrap_err()
            .contains("coins.pp")
    );

    let text = manifest(json!({ "currency": [
        { "id": "n", "label": "Name", "slot": "resourceData", "path": "name" }
    ]}));
    assert!(
        validate_rewards_content(&text)
            .unwrap_err()
            .contains("not a number")
    );

    let twice = manifest(json!({
        "currency": [{ "id": "gp", "label": "Gold", "slot": "resourceData", "path": "coins.gp" }],
        "advancement": [{ "id": "gp", "label": "XP", "slot": "traitData", "path": "experience" }]
    }));
    assert!(
        validate_rewards_content(&twice)
            .unwrap_err()
            .contains("twice")
    );

    let slot = manifest(json!({ "advancement": [
        { "id": "xp", "label": "XP", "slot": "spellData", "path": "experience" }
    ]}));
    assert!(
        validate_rewards_content(&slot)
            .unwrap_err()
            .contains("spellData")
    );
}
