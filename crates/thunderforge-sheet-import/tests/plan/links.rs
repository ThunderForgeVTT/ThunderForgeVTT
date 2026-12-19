//! Spec 119 T092: an existing link matches the sheet's row by the piece it
//! points at, whatever kind or name it reads back as.

use super::*;

/// The Longsword attack as the first import staged it, and the actor's
/// link to that piece read back under the staged piece's kind, "feature".
fn attack_linked_as_feature() -> (Index, ActorSnapshot) {
    let first = plan(
        &mapping(),
        Some(attack_as_ability),
        &reading(),
        &Corrections::new(),
        &first_import(),
        &Index::default(),
    );
    let attack = first.content.iter().find(|c| c.kind == "attack").unwrap();
    let index = Index(BTreeMap::from([(
        ("attack".to_string(), attack.normalised.clone()),
        Indexed::Staged {
            id: "staged-1".into(),
            content_hash: attack.content_hash.clone(),
        },
    )]));
    let current = ActorSnapshot {
        is_reimport: true,
        values: BTreeMap::new(),
        links: vec![CurrentLink {
            kind: "feature".into(),
            name: "Longsword".into(),
            id: "staged-1".into(),
            staged: true,
        }],
    };
    (index, current)
}

#[test]
fn an_attack_linked_before_and_read_back_as_a_feature_stays_linked() {
    let (index, current) = attack_linked_as_feature();
    let again = plan(
        &mapping(),
        Some(attack_as_ability),
        &reading(),
        &Corrections::new(),
        &current,
        &index,
    );
    let rows: Vec<&ContentChange> = again
        .content
        .iter()
        .filter(|c| matches!(&c.resolution, Resolution::StagedExisting { id } if id == "staged-1"))
        .collect();
    assert_eq!(rows.len(), 1, "one row for the piece: {rows:#?}");
    assert_eq!(rows[0].kind, "attack");
    assert!(rows[0].linked, "linked already");
    assert!(!rows[0].removed, "still on the sheet");
    assert!(again.content.iter().all(|c| !c.removed));
    // The plan, and so its hash, is the same however often it is made.
    let twice = plan(
        &mapping(),
        Some(attack_as_ability),
        &reading(),
        &Corrections::new(),
        &current,
        &index,
    );
    assert_eq!(plan_hash(&again), plan_hash(&twice));
}

#[test]
fn an_item_carried_under_another_name_is_matched_by_the_item() {
    let mut r = reading();
    r.content.push(NamedContent {
        kind: "item".into(),
        name: Field::read("Hempen Rope".into(), src(2, "Hempen Rope")),
        ..NamedContent::default()
    });
    let index = Index(BTreeMap::from([(
        ("item".to_string(), "hempen rope".to_string()),
        Indexed::World {
            id: "w-rope".into(),
        },
    )]));
    let current = ActorSnapshot {
        is_reimport: true,
        values: BTreeMap::new(),
        links: vec![CurrentLink {
            kind: "item".into(),
            name: "Rope, hempen (50 feet)".into(),
            id: "w-rope".into(),
            staged: false,
        }],
    };
    let again = plan(&mapping(), None, &r, &Corrections::new(), &current, &index);
    let rope: Vec<&ContentChange> = again
        .content
        .iter()
        .filter(|c| {
            c.resolution
                == Resolution::World {
                    id: "w-rope".into(),
                }
        })
        .collect();
    assert_eq!(rope.len(), 1, "{rope:#?}");
    assert!(rope[0].linked && !rope[0].removed);
}
