//! Spec 126 T068: the SRD 5.2.1 content this pack ships, generated from the
//! PDF by `scripts/srd/generate.mjs`, is whole, attributed and readable by
//! the rules it carries.

use crate::srd_content::{creatures, spells, SrdFile, SRD_PDF_SHA256};
use crate::stat_blocks::stat_blocks;
use serde_json::Value;
use std::collections::BTreeSet;
use thunderforge_rules::block::RulesBlock;

fn manifest() -> Value {
    serde_json::from_str(include_str!("../../system.json")).expect("system.json parses")
}

fn attributed<T>(file: &SrdFile<T>) {
    assert_eq!(file.source, "System Reference Document 5.2.1");
    assert_eq!(file.license_name, "CC-BY-4.0");
    assert!(file.attribution.contains("Wizards of the Coast LLC"));
    assert!(file
        .attribution
        .contains("creativecommons.org/licenses/by/4.0"));
    assert_eq!(file.pdf_sha256, SRD_PDF_SHA256);
}

fn once_each<'a>(names: impl Iterator<Item = &'a str> + Clone) {
    let unique: BTreeSet<&str> = names.clone().collect();
    assert_eq!(unique.len(), names.count(), "a name twice");
}

/// `(name, rules)` of every entry of both files.
fn all_rules() -> Vec<(String, Option<Value>)> {
    let spells = spells().entries.into_iter().map(|s| (s.name, s.rules));
    let creatures = creatures().entries.into_iter().map(|c| (c.name, c.rules));
    spells.chain(creatures).collect()
}

#[test]
fn both_files_carry_the_attribution_and_the_pdfs_hash() {
    attributed(&spells());
    attributed(&creatures());
}

#[test]
fn the_whole_srd_is_there_once_by_name() {
    // SRD 5.2.1 prints 339 spells; the reader may leave out a few it cannot
    // name, never many.
    let spells = spells();
    assert!(
        spells.entries.len() >= 330,
        "{} spells",
        spells.entries.len()
    );
    let creatures = creatures();
    assert!(
        creatures.entries.len() >= 320,
        "{} creatures",
        creatures.entries.len()
    );
    once_each(spells.entries.iter().map(|e| e.name.as_str()));
    once_each(creatures.entries.iter().map(|e| e.name.as_str()));
    for name in ["Fireball", "Hold Person", "Acid Splash"] {
        assert!(spells.entries.iter().any(|s| s.name == name), "{name}");
    }
    for name in ["Fire Elemental", "Skeleton", "Troll", "Adult Red Dragon"] {
        assert!(creatures.entries.iter().any(|c| c.name == name), "{name}");
    }
}

#[test]
fn every_entrys_rules_validate_against_the_manifest() {
    let manifest = manifest();
    let mut errors = Vec::new();
    for (name, rules) in all_rules() {
        let Some(rules) = rules else { continue };
        let block: RulesBlock = match serde_json::from_value(rules) {
            Ok(block) => block,
            Err(error) => {
                errors.push(format!("{name}: {error}"));
                continue;
            }
        };
        if let Err(found) = block.validate(&manifest) {
            errors.push(format!("{name}: {}", found.join("; ")));
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn a_creature_reads_its_traits_as_printed() {
    let fire = creatures()
        .entries
        .into_iter()
        .find(|c| c.name == "Fire Elemental")
        .expect("Fire Elemental");
    assert_eq!(fire.resistances, ["bludgeoning", "piercing", "slashing"]);
    assert_eq!(fire.immunities, ["fire", "poison"]);
    assert!(fire.condition_immunities.contains(&"poisoned".to_string()));
    assert_eq!(fire.armor_class.as_deref(), Some("13"));
}

#[test]
fn the_stat_blocks_traits_are_the_generated_ones() {
    let generated = creatures();
    for block in stat_blocks() {
        let creature = generated
            .entries
            .iter()
            .find(|c| c.name == block.name)
            .unwrap_or_else(|| panic!("{} is not in the generated creatures", block.name));
        assert_eq!(block.resistances, creature.resistances, "{}", block.name);
        assert_eq!(
            block.vulnerabilities, creature.vulnerabilities,
            "{}",
            block.name
        );
        assert_eq!(block.immunities, creature.immunities, "{}", block.name);
        assert_eq!(
            block.condition_immunities, creature.condition_immunities,
            "{}",
            block.name
        );
    }
}
