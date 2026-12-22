//! Spec 126 T061: the pack's own `rulesPhrases` are valid and read SRD 5.2.1
//! save sentences into rules that validate against the same manifest.
//!
//! Quoted text: System Reference Document 5.2.1 by Wizards of the Coast LLC,
//! https://www.dndbeyond.com/srd, CC-BY-4.0
//! (https://creativecommons.org/licenses/by/4.0/legalcode).

use serde_json::Value;
use thunderforge_content::phrases::{read_rules, read_traits};
use thunderforge_rules::block::RulesBlock;
use thunderforge_rules::manifest::{validate_rules_content, PhraseKind};
use thunderforge_rules::status::{of, StatusKind};

fn manifest() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../system.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("manifest")).expect("json")
}

fn read(texts: &[&str]) -> RulesBlock {
    let value = read_rules(PhraseKind::Spell, texts, &manifest()).expect("read");
    serde_json::from_value(value).expect("a rules block")
}

#[test]
fn the_phrases_are_valid() {
    assert_eq!(validate_rules_content(&manifest()), Vec::<String>::new());
}

#[test]
fn hold_person_runs_partly() {
    // p. 141
    let rules = read(&[
        "Concentration, up to 1 minute",
        "Choose a Humanoid that you can see within range. The target must succeed on a Wisdom saving throw or have the Paralyzed condition for the duration. At the end of each of its turns, the target repeats the save, ending the spell on itself on a success.",
    ]);
    rules.validate(&manifest()).expect("valid");
    let save = rules.save.as_ref().expect("a save");
    assert_eq!(save.ability, "wisdom");
    assert_eq!(save.on_fail.conditions, ["paralyzed"]);
    assert!(rules.concentration && rules.repeat.is_some());
    assert_eq!(
        of(Some(&rules), true, &manifest(), None).status,
        StatusKind::Partly
    );
}

#[test]
fn fireball_reads_its_half_damage_save() {
    // p. 132
    let rules = read(&[
        "Instantaneous",
        "A bright streak flashes from you to a point you choose within range and then blossoms with a low roar into a fiery explosion. Each creature in a 20-foot-radius Sphere centered on that point makes a Dexterity saving throw, taking 8d6 Fire damage on a failed save or half as much damage on a successful one. Flammable objects in the area that aren’t being worn or carried start burning.",
    ]);
    rules.validate(&manifest()).expect("valid");
    assert_eq!(
        rules.save.as_ref().map(|s| s.ability.as_str()),
        Some("dexterity")
    );
}

#[test]
fn an_immunity_line_splits() {
    // p. 307
    let traits = read_traits("Poison; Exhaustion, Poisoned", &manifest());
    assert_eq!(traits.damage_types, ["poison"]);
    assert_eq!(traits.conditions, ["exhaustion", "poisoned"]);
    assert!(traits.unknown.is_empty());
}

#[test]
fn acid_splash_reads_its_save_or_take_damage() {
    // p. 107
    let rules = read(&[
        "Instantaneous",
        "You create an acidic bubble at a point within range, where it explodes in a 5-foot-radius Sphere. Each creature in that Sphere must succeed on a Dexterity saving throw or take 1d6 Acid damage.",
    ]);
    rules.validate(&manifest()).expect("valid");
    let save = rules.save.as_ref().expect("a save");
    assert_eq!(save.ability, "dexterity");
    assert_eq!(
        save.on_fail.damage,
        thunderforge_rules::block::DamageOutcome::Full
    );
    assert_eq!(
        save.on_success.damage,
        thunderforge_rules::block::DamageOutcome::None
    );
}

#[test]
fn freezing_sphere_reads_on_failed_save_without_its_article() {
    // p. 134: the SRD prints "on failed save" here.
    let rules = read(&[
        "Instantaneous",
        "Each creature in that area makes a Constitution saving throw, taking 10d6 Cold damage on failed save or half as much damage on a successful one.",
    ]);
    rules.validate(&manifest()).expect("valid");
    let save = rules.save.as_ref().expect("a save");
    assert_eq!(save.ability, "constitution");
    assert_eq!(
        save.on_success.damage,
        thunderforge_rules::block::DamageOutcome::Half
    );
}
