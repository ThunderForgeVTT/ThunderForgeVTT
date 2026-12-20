//! Spec 122: what a piece is compared by, when the pack says it is not the
//! whole of its fields, and how merged rows keep every choice.

use super::*;

fn feature(
    name: &str,
    description: &str,
    choice: Option<&str>,
    details: Option<&str>,
) -> NamedContent {
    NamedContent {
        kind: "feature".into(),
        name: Field::read(name.into(), src(2, name)),
        fields: BTreeMap::from([("description".to_string(), json!(description))]),
        link: ContentLink {
            choice: choice.map(str::to_string),
            details: details.map(str::to_string),
            ..ContentLink::default()
        },
    }
}

/// A pack that compares a feature by its description's words alone.
fn words_only(_: &ImportedCharacter, _: &ActorSnapshot, plan: &mut ImportPlan) {
    for change in &mut plan.content {
        if change.kind == "feature" {
            let text = change.fields["description"].as_str().unwrap_or_default();
            let words: String = text.chars().filter(|c| !c.is_ascii_digit()).collect();
            change.identity = Some(json!({ "description": words }));
        }
    }
}

fn plan_with_hook(r: &ImportedCharacter, index: &Index) -> ImportPlan {
    plan(
        &mapping(),
        Some(words_only),
        r,
        &Corrections::new(),
        &first_import(),
        index,
    )
}

#[test]
fn a_change_is_hashed_by_its_identity_when_the_pack_gives_one() {
    let mut sixteen = reading();
    sixteen
        .content
        .push(feature("Unarmored Defense", "Your AC is 16.", None, None));
    let mut seventeen = reading();
    seventeen
        .content
        .push(feature("Unarmored Defense", "Your AC is 17.", None, None));
    let first = plan_with_hook(&sixteen, &Index::default());
    let ud = |p: &ImportPlan| {
        p.content
            .iter()
            .find(|c| c.name == "Unarmored Defense")
            .cloned()
            .unwrap()
    };
    let staged = ud(&first);
    assert_eq!(
        staged.content_hash,
        content_hash("feature", &json!({ "description": "Your AC is ." }))
    );
    // The fields themselves are kept as printed.
    assert_eq!(staged.fields["description"], json!("Your AC is 16."));

    let index = Index(BTreeMap::from([(
        ("feature".to_string(), "unarmored defense".to_string()),
        Indexed::Staged {
            id: "staged-1".into(),
            content_hash: staged.content_hash.clone(),
        },
    )]));
    let second = plan_with_hook(&seventeen, &index);
    assert_eq!(
        ud(&second).resolution,
        Resolution::StagedExisting {
            id: "staged-1".into()
        }
    );
}

/// A pack that renames a piece: the change is looked up again by its new
/// name even when its hash did not change.
fn rename(_: &ImportedCharacter, _: &ActorSnapshot, plan: &mut ImportPlan) {
    for change in &mut plan.content {
        if change.name == "Speed" {
            change.name = "Stonekin Speed".into();
            change.normalised = normalise_name(&change.name);
        }
    }
}

#[test]
fn a_change_the_pack_renames_is_looked_up_again() {
    let mut r = reading();
    r.content
        .push(feature("Speed", "You walk far.", None, None));
    let index = Index(BTreeMap::from([(
        ("feature".to_string(), "speed".to_string()),
        Indexed::World {
            id: "goblin-speed".into(),
        },
    )]));
    let planned = plan(
        &mapping(),
        Some(rename),
        &r,
        &Corrections::new(),
        &first_import(),
        &index,
    );
    let speed = planned
        .content
        .iter()
        .find(|c| c.name == "Stonekin Speed")
        .unwrap();
    assert_eq!(speed.resolution, Resolution::StagedNew);
}

#[test]
fn merged_rows_keep_every_choice_and_their_texts() {
    let mut r = reading();
    r.content.push(feature(
        "Weapon Mastery",
        "",
        Some("Halberd (Cleave); Light Hammer (Nick)"),
        Some("Cleave text."),
    ));
    r.content.push(feature(
        "Weapon Mastery",
        "",
        Some("Spear (Sap)"),
        Some("Sap text."),
    ));
    let planned = run(&r, &Corrections::new(), &first_import());
    let mastery: Vec<_> = planned
        .content
        .iter()
        .filter(|c| c.normalised == "weapon mastery")
        .collect();
    assert_eq!(mastery.len(), 1);
    assert_eq!(
        mastery[0].link.choice.as_deref(),
        Some("Halberd (Cleave); Light Hammer (Nick); Spear (Sap)")
    );
    assert_eq!(
        mastery[0].link.details.as_deref(),
        Some("Cleave text.\n\nSap text.")
    );
}

#[test]
fn a_plan_without_identity_details_or_attack_serialises_as_before() {
    let planned = run(&reading(), &Corrections::new(), &first_import());
    let value = serde_json::to_value(&planned).unwrap();
    for change in value["content"].as_array().unwrap() {
        assert!(change.get("identity").is_none());
        assert!(change["link"].get("details").is_none());
        assert!(change["link"].get("attack").is_none());
    }
}
