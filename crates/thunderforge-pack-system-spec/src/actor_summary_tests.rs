//! Spec 132: the `actor_summary` block, its install-time checks and what it
//! reads from a sheet.

use super::{SystemActorSummary, validate_actor_summary_content};
use serde_json::{Value, json};

fn manifest(block: Value) -> Value {
    json!({
        "data_types": { "trait_data": { "properties": {
            "rank": { "type": "integer" },
            "calling": { "type": "string" },
            "callings": { "type": "array", "items": { "type": "object", "properties": {
                "name": { "type": "string" }
            } } }
        } } },
        "actor_summary": block,
    })
}

fn callings() -> Value {
    json!({
        "level": { "label": "Rank", "sources": [{ "slot": "traitData", "field": "rank" }] },
        "class": { "label": "Calling", "sources": [
            { "slot": "traitData", "field": "callings", "each": "name" },
            { "slot": "traitData", "field": "calling" }
        ] }
    })
}

fn refusal(block: Value) -> String {
    validate_actor_summary_content(&manifest(block)).expect_err("refused")
}

#[test]
fn absent_empty_and_well_formed_blocks_are_accepted() {
    for block in [Value::Null, json!({}), callings()] {
        validate_actor_summary_content(&manifest(block)).expect("accepted");
    }
}

#[test]
fn a_source_must_point_at_a_declared_field() {
    let fact = |slot: &str, field: &str| json!({ "race": { "label": "Kin", "sources": [{ "slot": slot, "field": field }] } });
    assert!(refusal(fact("traitData", "kin")).contains("actor_summary.race.sources[0]"));
    assert!(refusal(fact("kinData", "calling")).contains("kinData"));
}

#[test]
fn a_property_read_from_each_item_must_be_declared() {
    let error = refusal(json!({ "class": { "label": "Calling", "sources": [
        { "slot": "traitData", "field": "callings", "each": "title" }
    ] } }));
    assert!(error.contains("title"), "{error}");
}

#[test]
fn a_fact_needs_a_label_a_source_and_no_unknown_key() {
    assert!(refusal(json!({ "level": { "label": " ", "sources": [{ "slot": "traitData", "field": "rank" }] } })).contains("label"));
    assert!(refusal(json!({ "level": { "label": "Rank", "sources": [] } })).contains("sources"));
    refusal(json!({ "alignment": { "label": "A", "sources": [] } }));
}

#[test]
fn the_first_source_with_a_value_wins() {
    let summary = SystemActorSummary::from_manifest(&manifest(callings()));
    let class = summary.class.expect("declared");
    let read = |sheet: Value| class.texts(|slot| sheet.get(slot));
    assert_eq!(
        read(json!({ "trait_data": {
            "calling": "Knight",
            "callings": [{ "name": " Knight " }, { "name": "Bard" }, { "name": "Bard" }, {}]
        } })),
        ["Knight", "Bard"]
    );
    assert_eq!(
        read(json!({ "trait_data": { "calling": "Knight", "callings": [] } })),
        ["Knight"]
    );
    assert!(read(json!({ "trait_data": { "calling": "  " } })).is_empty());
    assert!(read(json!({ "trait_data": { "calling": 4, "callings": "x" } })).is_empty());
    assert!(read(json!({})).is_empty());
}

#[test]
fn a_level_is_a_whole_number_in_range() {
    let summary = SystemActorSummary::from_manifest(&manifest(callings()));
    let level = summary.level.expect("declared");
    let read = |value: Value| {
        let sheet = json!({ "trait_data": { "rank": value } });
        level.number(|slot| sheet.get(slot))
    };
    assert_eq!(read(json!(5)), Some(5));
    assert_eq!(read(json!(0)), Some(0));
    for odd in [
        json!(-1),
        json!(2.5),
        json!("5"),
        json!(9_999_999_999_i64),
        Value::Null,
    ] {
        assert_eq!(read(odd), None);
    }
}

#[test]
fn a_manifest_without_the_block_declares_nothing() {
    assert_eq!(
        SystemActorSummary::from_manifest(&json!({})),
        SystemActorSummary::default()
    );
}
