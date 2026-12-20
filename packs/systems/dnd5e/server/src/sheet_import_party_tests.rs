//! Spec 122: two characters' sheets printing the same rules with their own
//! numbers, planned through the 5e refine hook. Fixtures: the invented
//! `barbarian12.pdf` and `barbarian12-twin.pdf`.

use super::refine;
use serde_json::{json, Value};
use thunderforge_pdf::Document;
use thunderforge_sheet_import::{
    plan, ActorSnapshot, ContentChange, ContentIndex, Corrections, ImportPlan, ImportedCharacter,
    Indexed, PlanCertainty, SheetMapping, SheetReader,
};
use thunderforge_system_dnd5e_sheet::DdbPdf;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../sheet/tests/fixtures");
const ONE: &str = "barbarian12.pdf";
const TWIN: &str = "barbarian12-twin.pdf";

fn reading(file: &str) -> ImportedCharacter {
    let bytes = std::fs::read(format!("{FIXTURES}/{file}")).expect(file);
    let doc = Document::from_bytes(&bytes).expect(file);
    DdbPdf.read(&doc).expect(file)
}

fn mapping() -> SheetMapping {
    let manifest: Value = serde_json::from_str(include_str!("../../system.json")).unwrap();
    SheetMapping::from_manifest(&manifest).unwrap().unwrap()
}

struct EmptyWorld;

impl ContentIndex for EmptyWorld {
    fn lookup(&self, _kind: &str, _normalised: &str) -> Option<Indexed> {
        None
    }
}

fn planned_reading(reading: &ImportedCharacter) -> ImportPlan {
    plan(
        &mapping(),
        Some(refine),
        reading,
        &Corrections::new(),
        &ActorSnapshot::default(),
        &EmptyWorld,
    )
}

fn planned(file: &str) -> ImportPlan {
    planned_reading(&reading(file))
}

#[track_caller]
fn content<'a>(plan: &'a ImportPlan, kind: &str, name: &str) -> &'a ContentChange {
    plan.content
        .iter()
        .find(|c| c.kind == kind && c.name == name)
        .unwrap_or_else(|| {
            let all: Vec<_> = plan
                .content
                .iter()
                .map(|c| format!("{} {}", c.kind, c.name))
                .collect();
            panic!("no {kind} {name}: {all:#?}")
        })
}

fn effects(change: &ContentChange) -> Value {
    change.link.attack.as_ref().expect("an attack on the link")["effects"].clone()
}

/// FR-010: the attack's numbers are the character's, on its link.
#[test]
fn an_attack_s_numbers_ride_on_the_character_s_link() {
    let one = planned(ONE);
    let twin = planned(TWIN);
    let unarmed = content(&one, "attack", "Unarmed Strike");
    assert_eq!(
        effects(unarmed),
        json!([
            { "effect_type": "ATTACK_ROLL", "formula": "1d20+8" },
            { "effect_type": "DAMAGE", "formula": "5" },
        ])
    );
    assert_eq!(
        effects(content(&twin, "attack", "Unarmed Strike"))[0]["formula"],
        json!("1d20+9")
    );
    // A weapon's ride on the item.
    let sword = content(&one, "item", "Longsword");
    assert_eq!(sword.link.attack.as_ref().unwrap()["to_hit"], json!(8));
    assert_eq!(
        content(&twin, "item", "Longsword")
            .link
            .attack
            .as_ref()
            .unwrap()["to_hit"],
        json!(9)
    );
}

/// FR-010, FR-012: a cantrip's attack rides on the spell's link, and a save
/// spell's printed DC is the caster's.
#[test]
fn a_spell_s_attack_and_save_are_the_caster_s() {
    let wizard = planned("wizard11-cleric1.pdf");
    let bolt = content(&wizard, "spell", "Fire Bolt");
    assert_eq!(effects(bolt)[0]["formula"], json!("1d20+9"));
    let cleric = planned("cleric-7.pdf");
    let flame = content(&cleric, "spell", "Sacred Flame");
    let attack = flame.link.attack.as_ref().expect("the save on the link");
    assert!(attack["save_dc"].is_number(), "{attack}");
    assert!(flame.identity.as_ref().unwrap().get("save_dc").is_none());
}

/// FR-011, FR-012: the numbers do not decide whether two pieces are one.
#[test]
fn two_characters_attacks_are_one_piece() {
    let one = planned(ONE);
    let twin = planned(TWIN);
    for (kind, name) in [("attack", "Unarmed Strike"), ("item", "Longsword")] {
        assert_eq!(
            content(&one, kind, name).content_hash,
            content(&twin, kind, name).content_hash,
            "{kind} {name}"
        );
    }
    // The world entry still holds the first importer's numbers, to roll
    // for whoever has none of their own.
    assert_eq!(
        content(&one, "attack", "Unarmed Strike").fields["attack"]["to_hit"],
        json!(8)
    );
}

/// FR-020, FR-021: computed numbers in a feature's text are the
/// character's; the rule is one piece.
#[test]
fn a_feature_s_printed_numbers_are_the_character_s() {
    let one = planned(ONE);
    let twin = planned(TWIN);
    for (kind, name) in [
        ("feature", "Unarmored Defense"),
        ("feature", "Relentless Rage"),
        ("feature", "Weapon Mastery"),
        ("feature", "Danger Sense"),
        ("feat", "Weapon Mastery"),
    ] {
        assert_eq!(
            content(&one, kind, name).content_hash,
            content(&twin, kind, name).content_hash,
            "{kind} {name}"
        );
    }
    let defense = content(&twin, "feature", "Unarmored Defense");
    let text = defense.link.details.as_deref().expect("its own text");
    assert!(text.contains("17"), "{text}");
    assert!(
        defense.fields["description"]
            .as_str()
            .unwrap()
            .contains("17"),
        "the piece keeps the text as printed"
    );
    // No numbers, no choice: nothing of its own.
    let danger = content(&one, "feature", "Danger Sense");
    assert_eq!(danger.link.details, None);
    assert_eq!(danger.identity, None);
    // Choices' text is the character's, kept whole.
    let feat = content(&one, "feat", "Weapon Mastery");
    let text = feat.link.details.as_deref().expect("the choices' text");
    assert!(text.contains("Cleave:") && text.contains("Sap:"), "{text}");
    assert_eq!(
        feat.link.choice.as_deref(),
        Some("Halberd (Cleave); Light Hammer (Nick); Spear (Sap)")
    );
}

/// FR-050 (research R8).
#[test]
fn rage_gets_the_barbarian_table_s_uses() {
    let one = planned(ONE);
    let rage = content(&one, "feature", "Rage");
    assert_eq!(rage.link.uses, Some(5));
    assert_eq!(rage.link.recharge.as_deref(), Some("long_rest"));
    assert_eq!(rage.certainty, PlanCertainty::Uncertain);
    let reason = rage.reason.as_deref().unwrap();
    assert!(reason.contains("level 12"), "{reason}");

    // A sheet that prints its uses is taken at its word.
    let mut printed = reading(ONE);
    for item in &mut printed.content {
        if item.name.value.as_deref() == Some("Rage") {
            item.link.uses = Some(3);
            item.link.recharge = Some("long_rest".into());
        }
    }
    let rage = planned_reading(&printed);
    let rage = content(&rage, "feature", "Rage");
    assert_eq!(rage.link.uses, Some(3));
    assert_eq!(rage.certainty, PlanCertainty::Read);
}
