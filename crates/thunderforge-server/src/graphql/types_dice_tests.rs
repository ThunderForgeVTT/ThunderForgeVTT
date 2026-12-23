//! Spec 128 FR-003, FR-008: a stored roll reads on the GraphQL roll as it
//! did, and the newer notation the ThunderForge dialect accepts (dice of
//! listed faces, penetrating and imploding rolls, labels) is carried, never
//! dropped or mislabelled. The records are synthetic.

use super::*;

fn die_of(stored: serde_json::Value) -> GraphQLDieOutcome {
    let die: thunderforge_dice::DieOutcome = serde_json::from_value(stored).unwrap();
    GraphQLDieOutcome::from(&die)
}

#[test]
fn stored_dice_read_as_they_did() {
    let d20 = die_of(serde_json::json!(
        {"sides":{"Numeric":20},"rolls":[1, 12],"kept":true,"final_value":12}
    ));
    assert_eq!(d20.sides_kind, DieSidesKind::Numeric);
    assert_eq!(d20.numeric_sides, Some(20));
    assert_eq!(d20.faces, None);
    assert_eq!(d20.rolls, vec![1, 12]);
    assert!(d20.steps.is_empty());
    assert_eq!(d20.final_value, 12);
    assert_eq!(d20.label, None);

    let exploded = die_of(serde_json::json!(
        {"sides":{"Numeric":6},"rolls":[1, 6, 3],"steps":["Reroll","Explode"],
         "kept":false,"final_value":9}
    ));
    assert_eq!(exploded.steps, vec![DieStep::Reroll, DieStep::Explode]);
    assert!(!exploded.kept);

    let fate = die_of(serde_json::json!(
        {"sides":"Fate","rolls":[-1],"kept":true,"final_value":-1}
    ));
    assert_eq!(
        (fate.sides_kind, fate.numeric_sides),
        (DieSidesKind::Fate, None)
    );
    let coin = die_of(serde_json::json!(
        {"sides":"Coin","rolls":[1],"kept":true,"final_value":1}
    ));
    assert_eq!(
        (coin.sides_kind, coin.numeric_sides),
        (DieSidesKind::Coin, None)
    );
}

#[test]
fn the_newer_notation_is_carried() {
    let faces = die_of(serde_json::json!(
        {"sides":{"Faces":[0, 0, 1, 1, 2, 3]},"rolls":[2],"kept":true,
         "final_value":2,"label":"fire"}
    ));
    assert_eq!(faces.sides_kind, DieSidesKind::Faces);
    assert_eq!(faces.numeric_sides, None);
    assert_eq!(faces.faces, Some(vec![0, 0, 1, 1, 2, 3]));
    assert_eq!(faces.label.as_deref(), Some("fire"));

    let chain = die_of(serde_json::json!(
        {"sides":{"Numeric":6},"rolls":[6, 4, 1],"steps":["Penetrate","Implode"],
         "kept":true,"final_value":8}
    ));
    assert_eq!(chain.steps, vec![DieStep::Penetrate, DieStep::Implode]);
}
