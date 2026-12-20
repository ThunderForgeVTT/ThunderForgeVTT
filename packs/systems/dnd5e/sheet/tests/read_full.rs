//! Spec 119: the reader reads the whole sheet, on the invented
//! `wizard11-cleric1.pdf` (contracts/reading-v2.md).

#[allow(dead_code)]
#[path = "fixtures/characters.rs"]
mod characters;
#[allow(dead_code)]
#[path = "fixtures/gen.rs"]
mod generator;
#[allow(dead_code)]
#[path = "fixtures/party.rs"]
mod party;
#[allow(dead_code)]
#[path = "fixtures/wizard11.rs"]
mod wizard11;

use std::path::PathBuf;

use serde_json::json;
use thunderforge_pdf::Document;
use thunderforge_sheet_import::{
    Certainty, Field, ImportedCharacter, NamedContent, Recognition, SheetReader,
};
use thunderforge_system_dnd5e_sheet::DdbPdf;

fn read(file: &str) -> ImportedCharacter {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file);
    let doc = Document::open(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert_eq!(DdbPdf.recognise(&doc), Recognition::Yes, "{file}");
    DdbPdf.read(&doc).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[track_caller]
fn got<T: Clone + std::fmt::Debug>(field: &Field<T>) -> T {
    assert_eq!(field.certainty, Certainty::Read, "{field:?}");
    field.value.clone().expect("a read field has a value")
}

fn named<'a>(c: &'a ImportedCharacter, kind: &str, name: &str) -> &'a NamedContent {
    c.content
        .iter()
        .find(|item| item.kind == kind && item.name.value.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no {kind} named {name}"))
}

fn names(c: &ImportedCharacter, kind: &str) -> Vec<String> {
    c.content
        .iter()
        .filter(|item| item.kind == kind)
        .map(|item| got(&item.name))
        .collect()
}

const WIZ: &str = "wizard11-cleric1.pdf";

fn class<'a>(c: &'a ImportedCharacter, name: &str) -> &'a thunderforge_sheet_import::ClassLevel {
    c.classes
        .iter()
        .find(|k| k.name.value.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no class {name}"))
}

/// FR-001, FR-002: a subclass is the choice under "<Class> Subclass"; a
/// feature's choice is its choice, never its activation.
#[test]
fn wizard11_subclass_and_choices() {
    let c = read(WIZ);
    assert_eq!(got(&class(&c, "Wizard").subclass), "Chronurgy Magic (EGtW)");
    let source = class(&c, "Wizard")
        .subclass
        .source
        .as_ref()
        .expect("a source");
    assert_eq!(source.text, "Chronurgy Magic (EGtW)");
    // No "Cleric Subclass" feature at Cleric 1: nothing to read.
    assert_eq!(class(&c, "Cleric").subclass.certainty, Certainty::Unread);

    let pick = named(&c, "feature", "Wizard Subclass");
    assert_eq!(pick.link.choice.as_deref(), Some("Chronurgy Magic (EGtW)"));
    assert!(!pick.fields.contains_key("activation"));
    let order = named(&c, "feature", "Divine Order");
    assert_eq!(order.link.choice.as_deref(), Some("Protector"));
    assert_eq!(order.link.granted_by, ["Cleric"]);
    assert!(!order.fields.contains_key("activation"));
    assert_eq!(order.link.uses, None);

    // Spec 048's fighter prints no subclass feature: unchanged.
    let fighter = read("fighter-5.pdf");
    assert_eq!(fighter.classes[0].subclass.certainty, Certainty::Unread);
    assert!(
        fighter
            .content
            .iter()
            .all(|item| item.link.choice.is_none())
    );
}

/// FR-003: every use-line form.
#[test]
fn wizard11_use_lines() {
    let c = read(WIZ);
    let uses = |name: &str| {
        let f = named(&c, "feature", name);
        (
            f.link.uses,
            f.link.recharge.clone(),
            f.fields.get("activation").cloned(),
        )
    };
    assert_eq!(
        uses("Arcane Recovery"),
        (Some(1), Some("long_rest".into()), Some(json!("Special")))
    );
    assert_eq!(
        uses("Chronal Shift"),
        (Some(2), Some("long_rest".into()), Some(json!("1 Reaction")))
    );
    assert_eq!(
        uses("Momentary Stasis"),
        (Some(5), Some("long_rest".into()), Some(json!("1 Action")))
    );
    // Named for the feature itself: the name is not repeated.
    assert_eq!(
        uses("Arcane Abeyance"),
        (Some(1), Some("short_rest".into()), Some(json!("Special")))
    );
    // A named part with no count: kept whole as the activation.
    let caster = named(&c, "feat", "War Caster");
    assert_eq!(caster.link.uses, None);
    assert_eq!(
        caster.fields["activation"],
        json!("Reactive Spell: 1 Reaction")
    );
    // A count that is not a number: kept as printed, no uses.
    assert_eq!(
        uses("Convergent Future"),
        (
            None,
            None,
            Some(json!("Proficiency Bonus / Long Rest \u{2022} 1 Action"))
        )
    );
}

/// FR-004 to FR-007.
#[test]
fn wizard11_names_sources_and_columns() {
    let c = read(WIZ);
    let asi = named(&c, "feature", "Ability Score Improvement");
    assert_eq!(asi.fields["source"], json!("PHB-2024 177"));
    // The sentence that runs from column one into column two is one.
    assert!(
        asi.fields["description"]
            .as_str()
            .unwrap()
            .ends_with("adds its edge to your initiative rolls."),
        "{:?}",
        asi.fields["description"]
    );
    // Column two opens with that word, not with a feature of its own.
    assert_eq!(
        named(&c, "feature", "Arcane Abeyance").fields["description"],
        json!("Fold a spell into a bead that someone else can break.")
    );
    // Runs of spaces are one, in features and items alike.
    named(&c, "feature", "Momentary Stasis");
    named(&c, "item", "Bell of Quiet");
    for item in c
        .content
        .iter()
        .filter(|i| matches!(i.kind.as_str(), "feature" | "feat" | "species_trait"))
    {
        assert!(
            item.fields.contains_key("source"),
            "{:?} has no source",
            item.name.value
        );
    }
    assert_eq!(
        named(&c, "species_trait", "Skillful").fields["source"],
        json!("PHB-2024 186")
    );
    assert_eq!(
        named(&c, "feature", "Archive Access").fields["source"],
        json!("BR 31")
    );
}

/// FR-010 to FR-015.
#[test]
fn wizard11_spells() {
    let c = read(WIZ);
    let alarm = named(&c, "spell", "Alarm");
    assert_eq!(alarm.fields["ritual"], json!(true));
    // A ritual's casting time is the spell's own; the ritual's ten minutes
    // D&D Beyond folds into some cells come off (T087).
    assert_eq!(alarm.fields["casting_time"], json!("1 minute"));
    assert!(!alarm.fields.contains_key("concentration"));
    let detect = named(&c, "spell", "Detect Magic");
    assert_eq!(detect.fields["ritual"], json!(true));
    assert_eq!(detect.fields["concentration"], json!(true));
    assert_eq!(
        detect.fields["duration"],
        json!("Concentration, up to 10 minutes")
    );
    assert_eq!(detect.fields["casting_time"], json!("1 action"));
    assert!(!names(&c, "spell").iter().any(|n| n.contains("[R]")));

    let touch = named(&c, "spell", "Vampiric Touch");
    assert_eq!(touch.fields["save_hit"], json!("CON 17 / +9"));
    assert_eq!(touch.fields["save_ability"], json!("con"));
    assert_eq!(touch.fields["save_dc"], json!(17));
    assert_eq!(touch.fields["attack_bonus"], json!(9));
    let toll = named(&c, "spell", "Toll the Dead");
    assert_eq!(toll.fields["save_ability"], json!("wis"));
    assert_eq!(toll.fields["save_dc"], json!(12));
    assert!(!toll.fields.contains_key("attack_bonus"));
    let bolt = named(&c, "spell", "Guiding Bolt");
    assert_eq!(bolt.fields["attack_bonus"], json!(4));
    assert!(!bolt.fields.contains_key("save_dc"));
    let step = named(&c, "spell", "Misty Step");
    for key in ["save_ability", "save_dc", "attack_bonus"] {
        assert!(!step.fields.contains_key(key), "{key}");
    }

    for (name, words) in [
        ("Fire Bolt", "1 action"),
        ("Misty Step", "1 bonus action"),
        ("Shield", "1 reaction"),
        // Rituals, printed plain ("1m") and folded ("11m", "1h + 10m",
        // "1A + 10m"): each is the spell's own casting time (T087).
        ("Identify", "1 minute"),
        ("Alarm", "1 minute"),
        ("Find Familiar", "1 hour"),
        ("Detect Magic", "1 action"),
        // Not a ritual: read as printed.
        ("Contingency", "1 hour + 10 minutes"),
    ] {
        assert_eq!(
            named(&c, "spell", name).fields["casting_time"],
            json!(words),
            "{name}"
        );
    }

    // "O" in every row and no "P": the sheet does not say.
    assert!(
        c.content
            .iter()
            .filter(|i| i.kind == "spell")
            .all(|s| s.link.prepared.is_none())
    );
    assert_eq!(
        named(&c, "spell", "Toll the Dead").link.granted_by,
        ["Cleric"]
    );
    assert_eq!(names(&c, "spell").len(), 4 + 7 + 2 + 1 + 1 + 1 + 1);
}

/// FR-020 to FR-024.
#[test]
fn wizard11_items() {
    let c = read(WIZ);
    let item = |name: &str| {
        let i = named(&c, "item", name);
        (
            i.link.quantity,
            i.fields.get("weight").and_then(|w| w.as_f64()),
        )
    };
    let daggers = c
        .content
        .iter()
        .filter(|i| i.kind == "item" && i.name.value.as_deref() == Some("Dagger"))
        .count();
    assert_eq!(daggers, 1);
    assert_eq!(item("Dagger"), (Some(2), Some(1.0)));
    assert_eq!(item("Flask of Oil"), (Some(10), Some(1.0)));
    assert_eq!(item("Parchment"), (Some(10), None));
    assert_eq!(item("Lucky Stone"), (Some(2), Some(2.0)));
    let stone = named(&c, "item", "Lucky Stone");
    assert_eq!(
        stone.name.certainty,
        Certainty::Uncertain {
            reason: "The sheet lists Lucky Stone more than once with different weights \
(2 lb., 3 lb.); check its weight."
                .into()
        }
    );
    let ring = named(&c, "item", "Ring of Warding");
    assert_eq!(ring.link.attuned, Some(true));
    assert_eq!(ring.link.quantity, Some(1));
    assert_eq!(
        c.content
            .iter()
            .filter(|i| i.name.value.as_deref() == Some("Ring of Warding"))
            .count(),
        1
    );
    assert!(c.content.iter().all(|i| i.link.equipped.is_none()));
    // Lucky Stone's name is in doubt, so count without `names`.
    assert_eq!(c.content.iter().filter(|i| i.kind == "item").count(), 9);
}

/// FR-030, FR-032, FR-040; FR-031 is the 5e pack's (sheet_import_tests.rs).
#[test]
fn wizard11_state() {
    let c = read(WIZ);
    assert_eq!(got(&c.identity.advancement), "milestone");
    assert_eq!(c.identity.xp.certainty, Certainty::Unread);
    let fighter = read("fighter-5.pdf");
    assert_eq!(got(&fighter.identity.advancement), "xp");
    assert_eq!(got(&fighter.identity.xp), 6500);
    assert_eq!(c.resources.hp_current.certainty, Certainty::Unread);

    assert_eq!(
        got(&c.proficiencies.save_modifiers),
        [thunderforge_sheet_import::SaveModifier {
            mode: "advantage".into(),
            amount: None,
            ability: "con".into(),
            condition: "to maintain Concentration".into(),
        }]
    );
    assert!(c.notes.iter().any(|n| n.label == "Saving throw modifiers"));
    // Not a sentence of the forms FR-032 reads: the notes only.
    let cleric = read("cleric-7.pdf");
    assert_eq!(
        cleric.proficiencies.save_modifiers.certainty,
        Certainty::Unread
    );
    assert!(
        cleric
            .notes
            .iter()
            .any(|n| n.label == "Saving throw modifiers")
    );
    // A blank box says there are none.
    assert!(got(&fighter.proficiencies.save_modifiers).is_empty());

    let cut = Certainty::Uncertain {
        reason:
            "D&D Beyond's PDF may have cut this off; check it against the character on D&D Beyond."
                .into(),
    };
    let traits = &c.persona["personality_traits"];
    assert_eq!(traits.certainty, cut);
    assert_eq!(
        traits.value.as_deref(),
        Some("Counts the pages of every book twice, and keeps a candle lit for")
    );
    assert_eq!(c.persona["ideals"].certainty, Certainty::Read);
    // A name, not a sentence: whole.
    assert_eq!(
        got(&c.persona["allies_and_organizations"]),
        "The Quiet Library"
    );
    // The last features column ends mid-sentence.
    assert_eq!(named(&c, "feature", "Archive Access").name.certainty, cut);
    assert_eq!(
        named(&c, "feat", "War Caster").name.certainty,
        Certainty::Read
    );
}
