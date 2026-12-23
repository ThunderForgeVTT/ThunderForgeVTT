//! Spec 128 FR-003: every shape of stored roll loads, shows and replays as it
//! did. The records are synthetic, one per shape `world_roll_records.detail`
//! has held; none is copied from a running instance.

use serde_json::{Value, json};

use crate::*;

/// One record per stored shape: before spec 083 (no steps), with steps,
/// Fate and coins, a dropped die, a success count, a clamped die, and a zero
/// total stored as -0.
fn shapes() -> Vec<(&'static str, Value)> {
    vec![
        (
            "1d20 + MODIFIER",
            json!({"formula":"1d20 + MODIFIER","dice":[
                {"sides":{"Numeric":20},"rolls":[14],"kept":true,"final_value":14}],
                "kind":{"Total":17.0}}),
        ),
        (
            "2d20kh1 + MODIFIER",
            json!({"formula":"2d20kh1 + MODIFIER","dice":[
                {"sides":{"Numeric":20},"rolls":[4],"kept":false,"final_value":4},
                {"sides":{"Numeric":20},"rolls":[16],"kept":true,"final_value":16}],
                "kind":{"Total":19.0}}),
        ),
        (
            "1d20r1 + MODIFIER",
            json!({"formula":"1d20r1 + MODIFIER","dice":[
                {"sides":{"Numeric":20},"rolls":[1, 12],"kept":true,"final_value":12}],
                "kind":{"Total":15.0}}),
        ),
        (
            "1d6x",
            json!({"formula":"1d6x","dice":[
                {"sides":{"Numeric":6},"rolls":[6, 6, 2],"steps":["Explode","Explode"],
                 "kept":true,"final_value":14}],
                "kind":{"Total":14.0}}),
        ),
        (
            "1d6r1x",
            json!({"formula":"1d6r1x","dice":[
                {"sides":{"Numeric":6},"rolls":[1, 6, 3],"steps":["Reroll","Explode"],
                 "kept":true,"final_value":9}],
                "kind":{"Total":9.0}}),
        ),
        (
            "4dF",
            json!({"formula":"4dF","dice":[
                {"sides":"Fate","rolls":[-1],"kept":true,"final_value":-1},
                {"sides":"Fate","rolls":[0],"kept":true,"final_value":0},
                {"sides":"Fate","rolls":[1],"kept":true,"final_value":1},
                {"sides":"Fate","rolls":[1],"kept":true,"final_value":1}],
                "kind":{"Total":1.0}}),
        ),
        (
            "2dc",
            json!({"formula":"2dc","dice":[
                {"sides":"Coin","rolls":[0],"kept":true,"final_value":0},
                {"sides":"Coin","rolls":[1],"kept":true,"final_value":1}],
                "kind":{"Total":1.0}}),
        ),
        (
            "2d10cs>=8",
            json!({"formula":"2d10cs>=8","dice":[
                {"sides":{"Numeric":10},"rolls":[9],"kept":true,"final_value":9},
                {"sides":{"Numeric":10},"rolls":[3],"kept":true,"final_value":3}],
                "kind":{"SuccessCount":1}}),
        ),
        (
            "2d6min3",
            json!({"formula":"2d6min3","dice":[
                {"sides":{"Numeric":6},"rolls":[1],"kept":true,"final_value":3},
                {"sides":{"Numeric":6},"rolls":[5],"kept":true,"final_value":5}],
                "kind":{"Total":8.0}}),
        ),
        (
            "-{1d6, 1d6}kh0",
            json!({"formula":"-{1d6, 1d6}kh0","dice":[
                {"sides":{"Numeric":6},"rolls":[2],"kept":false,"final_value":2},
                {"sides":{"Numeric":6},"rolls":[5],"kept":false,"final_value":5}],
                "kind":{"Total":-0.0}}),
        ),
    ]
}

fn bindings() -> PlaceholderBindings {
    [("MODIFIER".to_string(), 3.0)].into()
}

#[test]
fn every_stored_shape_loads_and_writes_back_unchanged() {
    for (formula, stored) in shapes() {
        let loaded: RollResolution = serde_json::from_value(stored.clone())
            .unwrap_or_else(|e| panic!("{formula} does not load: {e}"));
        assert_eq!(loaded.formula, formula);
        // Written back, it is the record it was: no label, no new field.
        let mut written = serde_json::to_value(&loaded).unwrap();
        let mut expected = stored.clone();
        for die in expected["dice"].as_array_mut().unwrap() {
            die.as_object_mut()
                .unwrap()
                .entry("steps")
                .or_insert(json!([]));
        }
        if let Some(Value::Array(dice)) = written.get_mut("dice") {
            for die in dice {
                assert!(die.get("label").is_none(), "{formula}: {die}");
            }
        }
        assert_eq!(written, expected, "{formula}");
    }
}

#[test]
fn every_stored_shape_shows_its_values() {
    for (formula, stored) in shapes() {
        let loaded: RollResolution = serde_json::from_value(stored.clone()).unwrap();
        for (die, raw) in loaded.dice.iter().zip(stored["dice"].as_array().unwrap()) {
            assert_eq!(die.final_value, raw["final_value"].as_i64().unwrap());
            assert!(die.label.is_none());
        }
        // A record without steps reads its extra rolls as rerolls: worth the
        // last one.
        if formula == "1d20r1 + MODIFIER" {
            assert_eq!(loaded.dice[0].natural_value(), 12);
        }
        if formula == "1d6x" || formula == "1d6r1x" {
            assert_eq!(loaded.dice[0].natural_value(), loaded.dice[0].final_value);
        }
        if formula == "2d6min3" {
            assert_eq!(loaded.dice[0].natural_value(), 1);
        }
        // The breakdown still explains it where it did.
        let explained = breakdown(formula, &loaded, &bindings());
        match formula {
            "1d20 + MODIFIER" | "2d20kh1 + MODIFIER" | "1d6x" | "4dF" | "2dc" => {
                assert!(matches!(explained, Some(Breakdown::Sum(_))), "{formula}")
            }
            "2d10cs>=8" => assert_eq!(
                explained,
                Some(Breakdown::Successes(vec![true, false])),
                "{formula}"
            ),
            _ => {}
        }
    }
}

#[test]
fn a_stored_roll_replays_keeping_its_own_dice() {
    for (formula, stored) in shapes() {
        let loaded: RollResolution = serde_json::from_value(stored).unwrap();
        let again = replay(
            Recorded {
                formula,
                bindings: &bindings(),
                resolution: &loaded,
            },
            None,
            ReplayEdit::None,
            &mut crate::parity_tests::SplitMix(1),
        )
        .unwrap_or_else(|e| panic!("{formula} does not replay: {e}"));
        let rolls = |r: &RollResolution| r.dice.iter().map(|d| d.rolls.clone()).collect::<Vec<_>>();
        assert_eq!(rolls(&again), rolls(&loaded), "{formula}");
        let total = |k: &ResolutionKind| match k {
            ResolutionKind::Total(t) => *t,
            ResolutionKind::SuccessCount(n) => *n as f64,
        };
        assert_eq!(total(&again.kind), total(&loaded.kind), "{formula}");
    }
}
