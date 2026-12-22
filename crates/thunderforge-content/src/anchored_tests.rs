//! Tests for the anchored reader (spec 049 FR-001a, FR-002, FR-003).
//!
//! The pattern used throughout is a creature anchored on a labelled armour
//! class, because that is the shape measured against 246 real books. No game
//! system is named: the labels come from the pattern, exactly as they do in
//! production.

use crate::anchored::entries;
use crate::{NameState, ReadValue, SourceLine};
use thunderforge_canvas_core::content_patterns::{
    FieldKind, FieldSpec, NamePosition, NamePreference, NameRule, Pattern, Shape,
};

fn line(text: &str, size: f64, bold: bool) -> SourceLine {
    SourceLine {
        text: text.to_string(),
        size,
        bold,
        page: 1,
        suspect: false,
        heading: false,
    }
}

fn pattern() -> Pattern {
    Pattern {
        kind: "creature".into(),
        shape: Shape::Anchored,
        anchor: Some("Armor Class".into()),
        name: NameRule {
            position: Some(NamePosition::Before),
            within_lines: Some(6),
            prefer: Some(NamePreference::Largest),
            style: None,
            ends_at: None,
        },
        fields: vec![
            FieldSpec {
                key: "armorClass".into(),
                label: "Armor Class".into(),
                value_kind: FieldKind::Integer,
            },
            FieldSpec {
                key: "hitPoints".into(),
                label: "Hit Points".into(),
                value_kind: FieldKind::Integer,
            },
            FieldSpec {
                key: "speed".into(),
                label: "Speed".into(),
                value_kind: FieldKind::Text,
            },
        ],
        confirmed_by: Vec::new(),
        confirm_within: None,
    }
}

#[test]
fn an_entry_is_read_with_its_name_and_declared_fields() {
    let lines = vec![
        line("ADULT RED DRAGON", 18.0, true),
        line("Gargantuan dragon, chaotic evil", 9.0, false),
        line("Armor Class 22", 9.0, false),
        line("Hit Points 546", 9.0, false),
        line("Speed 40 ft., fly 80 ft.", 9.0, false),
    ];
    let found = entries(&lines, &pattern());
    assert_eq!(found.len(), 1);
    let entry = &found[0];
    assert_eq!(entry.name, "ADULT RED DRAGON");
    assert_eq!(entry.name_state, NameState::Clear);
    assert_eq!(entry.kind, "creature");
    assert_eq!(entry.values["armorClass"], ReadValue::Clear("22".into()));
    assert_eq!(entry.values["hitPoints"], ReadValue::Clear("546".into()));
}

#[test]
fn a_field_that_was_not_found_is_unread_and_carries_no_value() {
    // FR-002: absence is recorded as absence. The enum makes "unread with a
    // value anyway" unrepresentable, and this is the test that says so.
    let lines = vec![
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
    ];
    let entry = &entries(&lines, &pattern())[0];
    assert_eq!(entry.values["hitPoints"], ReadValue::Unread);
    assert!(entry.values["hitPoints"].text().is_none());
}

#[test]
fn every_declared_field_appears_even_when_absent() {
    // A caller must be able to tell "looked for and not found" from "never
    // asked about". Both are in the map; neither is missing from it.
    let lines = vec![
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
    ];
    let entry = &entries(&lines, &pattern())[0];
    assert_eq!(entry.values.len(), 3);
    assert!(entry.values.contains_key("speed"));
}

#[test]
fn a_value_that_will_not_parse_is_uncertain_with_its_text_kept() {
    // Never coerced, never dropped. "natural armor" is what the book says.
    let lines = vec![
        line("OWLBEAR", 14.0, true),
        line("Armor Class thirteen (natural armor)", 9.0, false),
    ];
    let entry = &entries(&lines, &pattern())[0];
    assert_eq!(
        entry.values["armorClass"],
        ReadValue::Uncertain("thirteen (natural armor)".into())
    );
}

#[test]
fn an_integer_may_be_followed_by_prose_and_still_read_cleanly() {
    // `17 (natural armor)` is what a real statblock says far more often than
    // a bare `17`, so a leading number is enough.
    let lines = vec![
        line("KNIGHT", 14.0, true),
        line("Armor Class 18 (plate)", 9.0, false),
    ];
    let entry = &entries(&lines, &pattern())[0];
    assert_eq!(
        entry.values["armorClass"],
        ReadValue::Clear("18 (plate)".into())
    );
}

#[test]
fn labels_are_matched_however_the_book_punctuates_them() {
    // Four forms, all learned from real books rather than from a spec.
    for text in [
        "Armor Class 15",
        "ARMOR CLASS 15",
        "Armor Class: 15",
        "Armor Class. 15",
    ] {
        let lines = vec![line("GOBLIN", 14.0, true), line(text, 9.0, false)];
        let found = entries(&lines, &pattern());
        assert_eq!(found.len(), 1, "{text} should be read");
        assert_eq!(found[0].values["armorClass"], ReadValue::Clear("15".into()));
    }
}

#[test]
fn two_entries_in_sequence_do_not_bleed_into_each_other() {
    let lines = vec![
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
        line("Hit Points 7", 9.0, false),
        line("ORC", 14.0, true),
        line("Armor Class 13", 9.0, false),
        line("Hit Points 15", 9.0, false),
    ];
    let found = entries(&lines, &pattern());
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].name, "GOBLIN");
    assert_eq!(found[0].values["hitPoints"], ReadValue::Clear("7".into()));
    assert_eq!(found[1].name, "ORC");
    assert_eq!(found[1].values["hitPoints"], ReadValue::Clear("15".into()));
}

#[test]
fn the_name_is_walked_back_past_intervening_lines() {
    // A running head and a page number between the name and the anchor is
    // ordinary in a real book, which is why the lookback is six and not one.
    let lines = vec![
        line("ANCIENT BLACK DRAGON", 18.0, true),
        line("Chapter 3: Monsters", 8.0, false),
        line("47", 8.0, false),
        line("Gargantuan dragon, chaotic evil", 9.0, false),
        line("Armor Class 22", 9.0, false),
    ];
    let entry = &entries(&lines, &pattern())[0];
    assert_eq!(entry.name, "ANCIENT BLACK DRAGON");
}

#[test]
fn an_entry_whose_name_was_never_found_is_kept_but_marked_uncertain() {
    // It still has an armour class, so it is still a creature. Throwing it
    // away loses more than flagging it does.
    let lines = vec![
        line("some ordinary prose running on", 9.0, false),
        line("Armor Class 15", 9.0, false),
        line("Hit Points 7", 9.0, false),
    ];
    let found = entries(&lines, &pattern());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name_state, NameState::Uncertain);
}

#[test]
fn an_anchor_inside_ordinary_prose_does_not_produce_an_entry() {
    // The false-positive guard: a block that matched the anchor but read none
    // of its declared fields is the label appearing in a sentence.
    let lines = vec![
        line("The Rules", 14.0, true),
        line("Armor Class", 9.0, false),
        line("is the number an attack must beat.", 9.0, false),
    ];
    assert!(entries(&lines, &pattern()).is_empty());
}

#[test]
fn a_name_that_is_not_language_is_refused_outright() {
    // A font with no ToUnicode map and no encoding decodes to raw glyph
    // indices, and a whole page arrives as `. / * D D & ! ! $ * D`. There is
    // nothing here for a person to correct, so it is refused rather than
    // flagged.
    //
    // The string matters: `* ROGGUDJRQV` — which is what such a name *looks*
    // like once a few glyphs happen to land on letters — is 11 letters out of
    // 14 characters and passes `is_mostly_letters` honestly. The guard catches
    // symbol soup, not plausible-looking nonsense, and the first version of
    // this test asserted otherwise.
    let lines = vec![
        line(". / * D D & ! ! $ * D", 14.0, true),
        line("Armor Class 15", 9.0, false),
    ];
    assert!(entries(&lines, &pattern()).is_empty());
}

#[test]
fn suspect_lines_make_a_suspect_entry() {
    // FR-004: the layout pass's distrust reaches the review, so a person can
    // see which entries came from pages the reader struggled with.
    let mut lines = vec![
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
    ];
    lines[1].suspect = true;
    assert!(entries(&lines, &pattern())[0].suspect);
}

#[test]
fn a_pattern_with_no_anchor_finds_nothing_rather_than_guessing() {
    let mut broken = pattern();
    broken.anchor = None;
    let lines = vec![
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
    ];
    assert!(entries(&lines, &broken).is_empty());
}

#[test]
fn the_page_a_thing_was_found_on_is_carried() {
    let mut lines = vec![
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
    ];
    lines[0].page = 212;
    lines[1].page = 212;
    assert_eq!(entries(&lines, &pattern())[0].page, 212);
}

/// Spec 126 T063 (FR-035): an anchored entry keeps the text it carries
/// beyond its fields, so its rules can be read at review time. The lines a
/// field was read from are not repeated in it; the text stays in the GM's
/// own world, as uploaded content already does (spec 049 SC-008).
#[test]
fn an_anchored_entry_keeps_its_text_beyond_its_fields() {
    let lines = vec![
        line("GOBLIN", 14.0, true),
        line("Small humanoid", 9.0, false),
        line("Armor Class 15", 9.0, false),
        line("Hit Points 7", 9.0, false),
        line("Speed 30 ft.", 9.0, false),
        line("", 9.0, false),
        line("Nimble Escape. The goblin can take the", 9.0, false),
        line("Disengage action as a bonus action.", 9.0, false),
    ];
    let found = entries(&lines, &pattern());
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].text.as_deref(),
        Some(
            "Small humanoid Nimble Escape. The goblin can take the \
             Disengage action as a bonus action."
        ),
    );
}

#[test]
fn an_anchored_entry_with_only_fields_has_no_text() {
    let lines = vec![
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
        line("Hit Points 7", 9.0, false),
    ];
    let found = entries(&lines, &pattern());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, None);
}

/// A pattern whose labels name the alternatives a book may print, as a pack
/// declares them: `"Armor Class | AC"`.
fn pattern_with_alternatives() -> Pattern {
    let mut p = pattern();
    p.anchor = Some("Armor Class | AC".into());
    p.fields = vec![
        FieldSpec {
            key: "armorClass".into(),
            label: "Armor Class | AC".into(),
            value_kind: FieldKind::Integer,
        },
        FieldSpec {
            key: "hitPoints".into(),
            label: "Hit Points | HP".into(),
            value_kind: FieldKind::Integer,
        },
        FieldSpec {
            key: "immunities".into(),
            label: "Immunities".into(),
            value_kind: FieldKind::Text,
        },
    ];
    p
}

/// Spec 126 T067: SRD 5.2.1 prints `AC` and `HP` where older books print
/// `Armor Class` and `Hit Points`; one pattern reads both. A label is a word:
/// `AC` does not begin `Actions`, so no stat block's actions heading is
/// taken for an anchor. And a list that ends in a comma carries on to the
/// next line.
///
/// Quoted lines: System Reference Document 5.2.1 by Wizards of the Coast LLC
/// (https://www.dndbeyond.com/srd), CC-BY-4.0, p. 284.
#[test]
fn alternative_labels_whole_words_and_continued_lists() {
    let lines = vec![
        line("Fire Elemental", 14.0, true),
        line("Large Elemental, Neutral", 9.0, false),
        line("AC 13 Initiative +3 (13)", 9.0, false),
        line("HP 93 (11d10 + 33)", 9.0, false),
        line(
            "Immunities Fire, Poison; Exhaustion, Grappled, Paralyzed,",
            9.0,
            false,
        ),
        line(
            "Petrified, Poisoned, Prone, Restrained, Unconscious",
            9.0,
            false,
        ),
        line("Actions", 11.0, true),
        line(
            "Multiattack. The elemental makes two Burn attacks.",
            9.0,
            false,
        ),
        line("GOBLIN", 14.0, true),
        line("Armor Class 15", 9.0, false),
        line("Hit Points 7", 9.0, false),
    ];
    let found = entries(&lines, &pattern_with_alternatives());
    let names: Vec<&str> = found.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Fire Elemental", "GOBLIN"], "Actions is no anchor");

    let elemental = &found[0];
    assert_eq!(
        elemental.values["armorClass"].text(),
        Some("13 Initiative +3 (13)")
    );
    assert!(matches!(
        elemental.values["armorClass"],
        ReadValue::Clear(_)
    ));
    assert_eq!(
        elemental.values["hitPoints"].text(),
        Some("93 (11d10 + 33)")
    );
    assert_eq!(
        elemental.values["immunities"].text(),
        Some(
            "Fire, Poison; Exhaustion, Grappled, Paralyzed, \
             Petrified, Poisoned, Prone, Restrained, Unconscious"
        ),
    );
    // The continued line is the field's, not the entry's text.
    let text = elemental.text.as_deref().unwrap_or_default();
    assert!(!text.contains("Petrified"), "{text}");
    assert!(text.contains("Multiattack"), "{text}");

    assert_eq!(found[1].values["armorClass"].text(), Some("15"));
}

/// Spec 126 T067: a label set alone on its line takes its value from the
/// lines after it, the first that parses as the field's kind within two;
/// those lines are the field's, not the entry's text. SRD 5.2.1 sets some
/// stat blocks this way (Oni, p. 312; Pseudodragon, p. 316), quoted under
/// CC-BY-4.0 from the System Reference Document 5.2.1 by Wizards of the
/// Coast LLC (https://www.dndbeyond.com/srd).
#[test]
fn a_bare_label_takes_its_value_from_the_next_lines() {
    let lines = vec![
        line("Oni", 14.0, true),
        line("Large Fiend, Lawful Evil", 9.0, false),
        line("AC", 9.0, false),
        line("17 Initiative +0 (10)", 9.0, false),
        line("HP 119 (14d10 + 42)", 9.0, false),
        line("Pseudodragon", 14.0, true),
        line("AC 14", 9.0, false),
        line("HP", 9.0, false),
        line("Initiative +2 (12)", 9.0, false),
        line("10 (3d4 + 3)", 9.0, false),
    ];
    let found = entries(&lines, &pattern_with_alternatives());
    assert_eq!(found.len(), 2);
    assert_eq!(
        found[0].values["armorClass"].text(),
        Some("17 Initiative +0 (10)")
    );
    assert!(matches!(found[0].values["armorClass"], ReadValue::Clear(_)));
    assert!(
        !found[0]
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("17 Initiative")
    );
    assert_eq!(found[1].values["hitPoints"].text(), Some("10 (3d4 + 3)"));
    assert!(
        found[1]
            .text
            .as_deref()
            .unwrap_or_default()
            .contains("Initiative +2")
    );
}

fn on_page(text: &str, size: f64, bold: bool, page: u32) -> SourceLine {
    SourceLine {
        page,
        ..line(text, size, bold)
    }
}

/// Spec 126 T067: a bare text label takes a value that starts with a number
/// (SRD 5.2.1's `CR` then `5 (XP 1,800; PB +3)`), never a sentence. And the
/// last entry of a kind stops by the end of the page after it begins, not at
/// the end of the book: SRD 5.2.1's last spell would otherwise carry every
/// chapter after it as its text.
#[test]
fn a_bare_text_label_takes_a_number_and_the_last_entry_stops() {
    let mut p = pattern_with_alternatives();
    p.fields.push(FieldSpec {
        key: "challenge".into(),
        label: "Challenge | CR".into(),
        value_kind: FieldKind::Text,
    });
    let lines = vec![
        on_page("Fire Elemental", 14.0, true, 284),
        on_page("AC 13", 9.0, false, 284),
        on_page("HP 93 (11d10 + 33)", 9.0, false, 284),
        on_page("CR", 9.0, false, 284),
        on_page("5 (XP 1,800; PB +3)", 9.0, false, 284),
        on_page(
            "Fire Aura. Each creature takes 5 (1d10) Fire damage.",
            9.0,
            false,
            285,
        ),
        on_page("Glossary", 14.0, true, 286),
        on_page("Every word a later chapter says.", 9.0, false, 286),
    ];
    let found = entries(&lines, &p);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].values["challenge"].text(),
        Some("5 (XP 1,800; PB +3)")
    );
    let text = found[0].text.as_deref().unwrap_or_default();
    assert!(text.contains("Fire Aura"), "{text}");
    assert!(!text.contains("later chapter"), "{text}");
}

/// Spec 126 T067: a label that ends in a colon and stands alone is waiting
/// for its value, so it takes the next line whatever it says (SRD 5.2.1 sets
/// some spells' `Duration:` over two lines). A bare label with no colon is
/// a heading and still reads no sentence.
#[test]
fn a_bare_label_with_a_colon_takes_the_next_line() {
    let mut p = pattern();
    p.anchor = Some("Casting Time".into());
    p.fields = vec![
        FieldSpec {
            key: "castingTime".into(),
            label: "Casting Time".into(),
            value_kind: FieldKind::Text,
        },
        FieldSpec {
            key: "duration".into(),
            label: "Duration".into(),
            value_kind: FieldKind::Text,
        },
    ];
    let lines = vec![
        line("Shield", 14.0, true),
        line("Casting Time: Reaction", 9.0, false),
        line("Duration:", 9.0, false),
        line("1 round", 9.0, false),
        line("Light", 14.0, true),
        line("Casting Time: Action", 9.0, false),
        line("Duration:", 9.0, false),
        line("Concentration, up to 1 hour", 9.0, false),
    ];
    let found = entries(&lines, &p);
    assert_eq!(found.len(), 2);
    assert_eq!(
        found[1].values["duration"].text(),
        Some("Concentration, up to 1 hour")
    );
    assert_eq!(found[1].text, None);
}

/// Spec 126 T067: a word broken over two lines is rejoined in the entry's
/// text. A syllable break reads as a hyphen set apart (`Dexter -`), a
/// compound's as a hyphen against its word (`40-foot-`), which keeps its
/// hyphen. Quoted from SRD 5.2.1 (CC-BY-4.0, Wizards of the Coast LLC),
/// Disintegrate and Flame Strike.
#[test]
fn a_word_broken_over_two_lines_is_rejoined() {
    let lines = vec![
        line("Disintegrate", 14.0, true),
        line("Armor Class 1", 9.0, false),
        line(
            "A creature targeted by this spell makes a Dexter -",
            9.0,
            false,
        ),
        line("ity saving throw in a 40-foot-", 9.0, false),
        line("high Cylinder.", 9.0, false),
    ];
    let found = entries(&lines, &pattern());
    assert_eq!(
        found[0].text.as_deref(),
        Some(
            "A creature targeted by this spell makes a Dexterity saving throw in a 40-foot-high Cylinder."
        ),
    );
}

/// Spec 126 T067: SRD 5.2.1 sets some trait labels apart from their value
/// (`Vulnerabilities`, then `Fire`, as the Ice Mephit's block has it). A
/// bare label takes a short next line that is not a sentence; a heading
/// followed by prose still reads nothing.
#[test]
fn a_bare_label_takes_a_short_value_but_never_a_sentence() {
    let mut p = pattern_with_alternatives();
    p.fields.push(FieldSpec {
        key: "vulnerabilities".into(),
        label: "Vulnerabilities".into(),
        value_kind: FieldKind::Text,
    });
    let lines = vec![
        line("Ice Mephit", 14.0, true),
        line("AC 11", 9.0, false),
        line("HP 21 (6d6)", 9.0, false),
        line("Vulnerabilities", 9.0, false),
        line("Fire", 9.0, false),
        line("Immunities Cold, Poison; Exhaustion, Poisoned", 9.0, false),
        line("Magma Mephit", 14.0, true),
        line("AC 11", 9.0, false),
        line("Vulnerabilities", 9.0, false),
        line(
            "A creature's vulnerabilities are listed in its stat block entry.",
            9.0,
            false,
        ),
    ];
    let found = entries(&lines, &p);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].values["vulnerabilities"].text(), Some("Fire"));
    assert_eq!(found[1].values["vulnerabilities"].text(), None);
}

/// A book that prints a name twice (a shadow layer over the heading) gives
/// two identical lines. The entry before it ends above both, so it never
/// carries the next creature's name as its last words.
#[test]
fn a_name_printed_twice_stays_with_its_own_entry() {
    let mut p = pattern();
    p.name.prefer = Some(NamePreference::Nearest);
    let lines = vec![
        line("Fire Elemental", 14.0, true),
        line("Armor Class 13", 9.0, false),
        line("Burn. Fire damage.", 9.0, false),
        line("Fire Giant", 14.0, true),
        line("Fire Giant", 14.0, true),
        line("Armor Class 18", 9.0, false),
    ];
    let found = entries(&lines, &p);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].name, "Fire Elemental");
    assert_eq!(found[0].text.as_deref(), Some("Burn. Fire damage."));
    assert_eq!(found[1].name, "Fire Giant");
}
