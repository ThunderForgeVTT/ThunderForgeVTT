//! Spec 122: what the owner's party's sheets printed that the reader missed,
//! on the invented `barbarian12.pdf` and `barbarian12-twin.pdf`.

use std::path::PathBuf;

use serde_json::json;
use thunderforge_pdf::Document;
use thunderforge_sheet_import::{
    Certainty, Field, ImportedCharacter, NamedContent, SaveModifier, SheetReader,
};
use thunderforge_system_dnd5e_sheet::DdbPdf;

fn read(file: &str) -> ImportedCharacter {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file);
    let doc = Document::open(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
    DdbPdf.read(&doc).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[track_caller]
fn got<T: Clone + std::fmt::Debug>(field: &Field<T>) -> T {
    assert_eq!(field.certainty, Certainty::Read, "{field:?}");
    field.value.clone().expect("a read field has a value")
}

#[track_caller]
fn named<'a>(c: &'a ImportedCharacter, kind: &str, name: &str) -> &'a NamedContent {
    c.content
        .iter()
        .find(|item| item.kind == kind && item.name.value.as_deref() == Some(name))
        .unwrap_or_else(|| {
            let all: Vec<_> = c
                .content
                .iter()
                .map(|i| format!("{} {:?}", i.kind, i.name.value))
                .collect();
            panic!("no {kind} named {name}: {all:#?}")
        })
}

fn note<'a>(c: &'a ImportedCharacter, label: &str) -> Option<&'a str> {
    c.notes
        .iter()
        .find(|n| n.label == label)
        .and_then(|n| n.text.value.as_deref())
}

const ONE: &str = "barbarian12.pdf";
const TWIN: &str = "barbarian12-twin.pdf";

/// FR-070.
#[test]
fn the_reader_is_version_three() {
    assert_eq!(read(ONE).reader.version, "3");
}

/// FR-001, FR-002, FR-003 (research R1).
#[test]
fn a_save_modifier_the_export_shortened_is_read() {
    let c = read(ONE);
    assert_eq!(
        got(&c.proficiencies.save_modifiers),
        [
            SaveModifier {
                mode: "advantage".into(),
                amount: None,
                ability: "dex".into(),
                condition: "unless you are Stunned".into(),
            },
            SaveModifier {
                mode: "advantage".into(),
                amount: None,
                ability: "all".into(),
                condition: "against being charmed".into(),
            },
        ]
    );
    assert_eq!(
        note(&c, "Saving throw modifiers"),
        Some(
            "Advantage on DEX saving throws unless you are Stunned.\nAdvantage against being charmed"
        )
    );
    let twin = read(TWIN);
    assert_eq!(
        got(&twin.proficiencies.save_modifiers),
        [SaveModifier {
            mode: "disadvantage".into(),
            amount: None,
            ability: "wis".into(),
            condition: "while you are frightened".into(),
        }]
    );
    assert_eq!(
        note(&twin, "Saving throw modifiers"),
        Some("Disadvantage on WIS saving throws while you are frightened.")
    );
}

/// FR-030, FR-031 (research R6).
#[test]
fn defences_printed_kind_first_are_read() {
    let c = read(ONE);
    assert_eq!(got(&c.defences.resistances), ["fire"]);
    assert_eq!(got(&c.defences.condition_immunities), ["poisoned"]);
    assert!(got(&c.defences.immunities).is_empty());
    assert_eq!(note(&c, "Defenses"), Some("Immunities - Bad Omens"));

    let twin = read(TWIN);
    assert!(got(&twin.defences.immunities).is_empty());
    assert_eq!(note(&twin, "Defenses"), Some("Immunities - Stray Thoughts"));

    // Spec 048's form still reads.
    let warforged = read("warforged-defences.pdf");
    assert_eq!(got(&warforged.defences.resistances), ["poison"]);
}

/// FR-040 (research R7): a generic trait name carries its species; one of
/// its own does not.
#[test]
fn generic_species_traits_carry_their_species() {
    let c = read(ONE);
    let speed = named(&c, "species_trait", "Stonekin Speed");
    assert_eq!(speed.link.granted_by, ["Stonekin"]);
    named(&c, "species_trait", "Stonekin Languages");
    named(&c, "species_trait", "Mountain Boon");
    let twin = read(TWIN);
    // The export heads the section "CINDERBORN SPECIES TRAITS": the word
    // "Species" is the heading's, not the species' name.
    let speed = named(&twin, "species_trait", "Cinderborn Speed");
    assert_eq!(speed.link.granted_by, ["Cinderborn"]);
    assert!(
        c.content
            .iter()
            .all(|i| i.name.value.as_deref() != Some("Speed"))
    );
}

/// FR-060, FR-061, FR-062 (research R9).
#[test]
fn every_choice_is_kept_and_its_text_is_the_character_s() {
    let c = read(ONE);
    let mastery: Vec<&NamedContent> = c
        .content
        .iter()
        .filter(|i| i.kind == "feat" && i.name.value.as_deref() == Some("Weapon Mastery"))
        .collect();
    assert_eq!(mastery.len(), 2, "the feat and its level 4 row");
    let first = mastery[0];
    assert_eq!(
        first.link.choice.as_deref(),
        Some("Halberd (Cleave); Light Hammer (Nick)")
    );
    let details = first.link.details.as_deref().expect("the choices' text");
    assert!(details.starts_with("Cleave: a halberd hit"), "{details}");
    assert!(details.contains("Nick: the light weapon"), "{details}");
    assert!(
        details.contains("Nick (Light Hammer): 1 Action"),
        "{details}"
    );
    assert!(
        !first.fields.contains_key("description"),
        "{:?}",
        first.fields
    );
    assert!(
        !first.fields.contains_key("activation"),
        "{:?}",
        first.fields
    );
    assert_eq!(mastery[1].link.choice.as_deref(), Some("Spear (Sap)"));

    // Uses printed under a choice are still the link's.
    let boon = named(&c, "species_trait", "Mountain Boon");
    assert_eq!(
        boon.link.choice.as_deref(),
        Some("Granite Hide (Stone Gift)")
    );
    assert_eq!(boon.link.uses, Some(4));
    assert_eq!(boon.link.recharge.as_deref(), Some("long_rest"));
    assert_eq!(
        boon.fields.get("description"),
        Some(&json!("You draw on one gift of your mountain forebears."))
    );
    let details = boon.link.details.as_deref().expect("the choice's text");
    assert!(details.contains("shrug off part of a blow"), "{details}");
    assert!(details.contains("1 Reaction"), "{details}");

    // A feature without choices is as before.
    let danger = named(&c, "feature", "Danger Sense");
    assert_eq!(danger.link.details, None);
    assert!(danger.fields.contains_key("description"));
}

/// Research R8: the sheet prints no uses for Rage; the reader says nothing.
#[test]
fn rage_is_read_with_no_uses() {
    let c = read(ONE);
    let rage = named(&c, "feature", "Rage");
    assert_eq!(rage.link.uses, None);
    assert_eq!(rage.link.granted_by, ["Barbarian"]);
}
