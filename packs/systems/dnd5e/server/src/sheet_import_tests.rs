//! Spec 048 T033: each fixture's reading, planned onto an empty 5e actor
//! through the pack's own declaration and refine hook
//! (contracts/sheet-mapping-5e.md).

use super::{refine, refine_json, SHEET_IMPORT};
use crate::validators::{
    validate_ability_data, validate_proficiency_data, validate_resource_data, validate_spell_data,
    validate_trait_data,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use thunderforge_canvas_core::system_rules::{
    DeclaredValue, DeclaredValueKind, DeclaredValues, Origin, SystemRules,
};
use thunderforge_pdf::Document;
use thunderforge_sheet_import::{
    plan, ActorSnapshot, ContentChange, ContentIndex, ContentTarget, Corrections, Field,
    ImportPlan, ImportedCharacter, Indexed, PlanCertainty, SheetMapping, SheetReader, SkillMark,
};
use thunderforge_system_dnd5e_sheet::DdbPdf;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../sheet/tests/fixtures");

/// Every fixture the reader takes as a D&D Beyond sheet.
const SHEETS: [&str; 8] = [
    "fighter-5.pdf",
    "fighter3-wizard2.pdf",
    "fighter3-wizard2-l6.pdf",
    "cleric-7.pdf",
    "rogue-4.pdf",
    "warforged-defences.pdf",
    "uncertain-mark.pdf",
    "wizard11-cleric1.pdf",
];

fn bytes(file: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}/{file}")).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn reading(file: &str) -> ImportedCharacter {
    let doc = Document::from_bytes(&bytes(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    DdbPdf.read(&doc).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn manifest() -> Value {
    serde_json::from_str(include_str!("../../system.json")).expect("system.json parses")
}

fn mapping() -> SheetMapping {
    SheetMapping::from_manifest(&manifest())
        .expect("the 5e sheetImport block is valid")
        .expect("the 5e manifest declares sheetImport")
}

/// A world with nothing in it: every piece of content is new.
struct EmptyWorld;

impl ContentIndex for EmptyWorld {
    fn lookup(&self, _kind: &str, _normalised: &str) -> Option<Indexed> {
        None
    }
}

fn plan_onto(reading: &ImportedCharacter, current: &ActorSnapshot) -> ImportPlan {
    plan(
        &mapping(),
        Some(refine),
        reading,
        &Corrections::new(),
        current,
        &EmptyWorld,
    )
}

fn planned(file: &str) -> ImportPlan {
    plan_onto(&reading(file), &ActorSnapshot::default())
}

/// What the plan writes to `target`, which it must write.
fn new(plan: &ImportPlan, target: &str) -> Value {
    let change = plan
        .fields
        .iter()
        .find(|f| f.target == target)
        .unwrap_or_else(|| panic!("no change to {target}"));
    change
        .new
        .clone()
        .unwrap_or_else(|| panic!("{target} is planned with no value"))
}

fn content<'a>(plan: &'a ImportPlan, kind: &str, name: &str) -> &'a ContentChange {
    plan.content
        .iter()
        .find(|c| c.kind == kind && c.name == name)
        .unwrap_or_else(|| panic!("no {kind} {name}"))
}

/// The data types an apply onto an empty actor would write.
fn written(plan: &ImportPlan) -> Map<String, Value> {
    let mut slots = Map::new();
    for change in plan.writes(&BTreeSet::new()) {
        let (slot, field) = change.target.split_once('.').expect("dataType.field");
        if slot == "actor" {
            continue;
        }
        let entry = slots
            .entry(slot.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        entry[field] = change.new.clone().expect("a write has a value");
    }
    slots
}

#[test]
fn the_declaration_parses_against_the_manifest() {
    let mapping = mapping();
    assert_eq!(mapping.readers, ["ddb-pdf"]);
    assert_eq!(mapping.notes, "trait_data.notes");
    assert_eq!(
        mapping.content.get("attack"),
        Some(&ContentTarget::Refine),
        "the hook decides whether an attack is an item or an ability"
    );
    assert_eq!(
        mapping.content.get("item"),
        Some(&ContentTarget::Item),
        "equipment lands as items"
    );
}

#[test]
fn a_fighter_lands_on_every_target_in_the_table() {
    let plan = planned("fighter-5.pdf");

    assert_eq!(new(&plan, "actor.label"), json!("Brannoc Vell"));
    assert_eq!(new(&plan, "trait_data.race"), json!("Human"));
    assert_eq!(new(&plan, "trait_data.background"), json!("Soldier"));
    assert_eq!(new(&plan, "trait_data.alignment"), json!("Lawful Neutral"));
    assert_eq!(new(&plan, "trait_data.size"), json!("medium"));
    assert_eq!(new(&plan, "trait_data.experience"), json!(6500));
    assert_eq!(new(&plan, "trait_data.level"), json!(5));
    assert_eq!(new(&plan, "trait_data.class"), json!("Fighter"));
    for target in [
        "ability_data.strength",
        "ability_data.dexterity",
        "ability_data.constitution",
        "ability_data.intelligence",
        "ability_data.wisdom",
        "ability_data.charisma",
        "ability_data.armor_class",
        "proficiency_data.armor",
        "proficiency_data.weapons",
        "proficiency_data.tools",
        "proficiency_data.languages",
        "resource_data.max_hp",
        "resource_data.temporary_hp",
        "resource_data.death_save_successes",
        "resource_data.death_save_failures",
        "resource_data.coins",
        "trait_data.inspiration",
        "trait_data.speed_walk",
        "trait_data.resistances",
        "trait_data.immunities",
        "trait_data.vulnerabilities",
        "trait_data.condition_immunities",
    ] {
        new(&plan, target);
    }
    for (target, value) in [
        ("trait_data.age", "34"),
        ("trait_data.eyes", "Grey"),
        ("trait_data.hair", "Black, cropped"),
        ("trait_data.skin", "Weathered"),
        ("trait_data.gender", "Male"),
        ("trait_data.faith", "The Lantern Keeper"),
        ("trait_data.allies_and_organizations", "The Ford Wardens"),
    ] {
        assert_eq!(new(&plan, target), json!(value), "{target}");
    }
    for target in [
        "trait_data.height",
        "trait_data.weight",
        "trait_data.personality_traits",
        "trait_data.ideals",
        "trait_data.bonds",
        "trait_data.flaws",
        "trait_data.backstory",
    ] {
        new(&plan, target);
    }

    // Saves under the pack's own ability names, and skills, each as the list
    // of ids the actor is proficient in: the shape the sheet, the stat
    // blocks and the rules read (spec 119 T089).
    assert_eq!(
        new(&plan, "proficiency_data.saving_throw_proficiencies"),
        json!(["constitution", "strength"])
    );
    assert_eq!(
        new(&plan, "proficiency_data.skill_proficiencies"),
        json!(["athletics", "intimidation", "perception", "survival"])
    );

    // The export leaves current hit points blank: on a first import that is
    // full health, as an assumption to check (spec 119 FR-031).
    let current = plan
        .fields
        .iter()
        .find(|f| f.target == "resource_data.current_hp")
        .expect("current hit points are planned");
    assert_eq!(current.certainty, PlanCertainty::Uncertain);
    assert_eq!(current.new, Some(json!(44)));
    assert_eq!(current.reason.as_deref(), Some(super::ASSUMED_FULL));
    assert_eq!(new(&plan, "trait_data.advancement"), json!("xp"));

    // Derived numbers are checked, never written.
    assert!(plan
        .checked
        .contains(&"derived.proficiency_bonus".to_string()));
    assert!(plan
        .checked
        .contains(&"derived.skill.athletics".to_string()));
    assert!(plan
        .fields
        .iter()
        .all(|f| !f.target.ends_with("proficiency_bonus")));
    // The player's name is read and kept nowhere.
    assert_eq!(plan.ignored, ["identity.player_name"]);
    // Spec 118 (G2): appearance has its own field now, not the notes.
    assert!(plan.unmapped.iter().all(|u| u.path != "persona.appearance"));
    assert!(plan
        .fields
        .iter()
        .any(|f| f.path == "persona.appearance" && f.target == "trait_data.appearance"));

    assert!(plan.content.iter().all(|c| c.kind != "spell"));
    assert_eq!(content(&plan, "feat", "Alert").target, ability("feat"));
    assert_eq!(
        content(&plan, "item", "Chain Mail").target,
        ContentTarget::Item
    );
}

fn ability(vocabulary: &str) -> ContentTarget {
    ContentTarget::Ability {
        vocabulary: vocabulary.to_string(),
    }
}

#[test]
fn a_multiclass_level_is_the_sum_of_its_classes() {
    let plan = planned("fighter3-wizard2.pdf");
    assert_eq!(new(&plan, "trait_data.level"), json!(5));
    assert_eq!(new(&plan, "trait_data.class"), json!("Fighter"));
    assert_eq!(
        new(&plan, "trait_data.classes"),
        json!([
            { "name": "Fighter", "level": 3, "hit_die": "d10" },
            { "name": "Wizard", "level": 2, "hit_die": "d6" }
        ])
    );

    let six = planned("fighter3-wizard2-l6.pdf");
    assert_eq!(new(&six, "trait_data.level"), json!(6));
}

#[test]
fn hit_dice_fold_into_the_legacy_string_largest_first() {
    let plan = planned("fighter3-wizard2.pdf");
    assert_eq!(
        new(&plan, "resource_data.hit_dice_pools"),
        json!([
            { "die": "d10", "total": 3, "used": 0 },
            { "die": "d6", "total": 2, "used": 0 }
        ])
    );
    assert_eq!(new(&plan, "resource_data.hit_dice"), json!("3d10 + 2d6"));
    assert_eq!(new(&plan, "resource_data.hit_dice_used"), json!(0));
}

fn field<'a>(plan: &'a ImportPlan, target: &str) -> &'a thunderforge_sheet_import::FieldChange {
    plan.fields
        .iter()
        .find(|f| f.target == target)
        .unwrap_or_else(|| panic!("{target} is planned"))
}

/// T086: the sheet never records spent hit dice. On a first import none
/// used is an assumption to check, as full hit points are; the dice
/// themselves are read.
#[test]
fn a_first_import_assumes_no_hit_dice_used() {
    let plan = planned("wizard11-cleric1.pdf");
    for target in [
        "resource_data.hit_dice_used",
        "resource_data.hit_dice_pools",
    ] {
        let change = field(&plan, target);
        assert_eq!(change.certainty, PlanCertainty::Uncertain, "{target}");
        assert_eq!(
            change.reason.as_deref(),
            Some(super::ASSUMED_NONE_USED),
            "{target}"
        );
    }
    assert_eq!(new(&plan, "resource_data.hit_dice_used"), json!(0));
    let folded = field(&plan, "resource_data.hit_dice");
    assert_eq!(folded.certainty, PlanCertainty::Read);
    assert_eq!(folded.reason, None);
}

/// T086: on a re-import spent hit dice are the table's play state, and
/// nothing is assumed about them.
#[test]
fn a_reimport_assumes_nothing_about_used_hit_dice() {
    let mut current = ActorSnapshot {
        is_reimport: true,
        ..ActorSnapshot::default()
    };
    current.values.insert(
        "resource_data.hit_dice_pools".to_string(),
        json!([
            { "die": "d10", "total": 3, "used": 1 },
            { "die": "d6", "total": 2, "used": 0 }
        ]),
    );
    let plan = plan_onto(&reading("fighter3-wizard2.pdf"), &current);
    for change in plan.fields.iter().filter(|f| f.target.contains("hit_dice")) {
        assert_ne!(
            change.reason.as_deref(),
            Some(super::ASSUMED_NONE_USED),
            "{}",
            change.target
        );
    }
    assert_eq!(new(&plan, "resource_data.hit_dice_used"), json!(1));
}

#[test]
fn used_hit_dice_are_the_table_s_and_carry_over() {
    let mut current = ActorSnapshot {
        is_reimport: true,
        ..ActorSnapshot::default()
    };
    current.values.insert(
        "resource_data.hit_dice_pools".to_string(),
        json!([{ "die": "d10", "total": 3, "used": 2 }]),
    );
    let plan = plan_onto(&reading("fighter3-wizard2.pdf"), &current);
    assert_eq!(
        new(&plan, "resource_data.hit_dice_pools"),
        json!([
            { "die": "d10", "total": 3, "used": 2 },
            { "die": "d6", "total": 2, "used": 0 }
        ])
    );
    assert_eq!(new(&plan, "resource_data.hit_dice_used"), json!(2));
}

#[test]
fn spellcasting_lands_per_class_and_the_first_is_the_actor_s() {
    let plan = planned("fighter3-wizard2.pdf");
    assert_eq!(
        new(&plan, "spell_data.spellcasting_classes"),
        json!([{ "class": "Wizard", "ability": "intelligence", "save_dc": 14, "attack_bonus": 6 }])
    );
    assert_eq!(
        new(&plan, "spell_data.spellcasting_ability"),
        json!("intelligence")
    );
    assert_eq!(new(&plan, "spell_data.spell_save_dc"), json!(14));
    assert_eq!(new(&plan, "spell_data.spell_attack_bonus"), json!(6));
    assert_eq!(
        new(&plan, "spell_data.spell_slots"),
        json!({ "level_1": 3 })
    );

    let cleric = planned("cleric-7.pdf");
    assert_eq!(
        new(&cleric, "spell_data.spell_slots"),
        json!({ "level_1": 4, "level_2": 3, "level_3": 3, "level_4": 1 })
    );
    assert_eq!(
        new(&cleric, "spell_data.spellcasting_ability"),
        json!("wisdom")
    );
    let bless = content(&cleric, "spell", "Bless");
    assert_eq!(bless.target, ability("spell"));
    assert_eq!(bless.link.granted_by, ["Life Domain"]);
    assert_eq!(bless.link.prepared, Some(true));
    assert_eq!(
        content(&cleric, "spell", "Guiding Bolt").link.prepared,
        Some(false)
    );
}

#[test]
fn a_weapon_in_the_equipment_carries_its_attack() {
    let plan = planned("fighter-5.pdf");
    let sword = content(&plan, "item", "Longsword");
    assert_eq!(sword.target, ContentTarget::Item);
    let attack = &sword.fields["attack"];
    assert_eq!(
        attack["effects"],
        json!([
            { "effect_type": "ATTACK_ROLL", "formula": "1d20+6" },
            { "effect_type": "DAMAGE", "formula": "1d8+3" }
        ])
    );
    assert_eq!(attack["reach"], json!(5));
    assert_eq!(attack["range_normal"], Value::Null);
    assert_eq!(attack["damage_type"], json!("slashing"));
    assert_eq!(attack["to_hit"], json!(6));
    // The row is the item's: it is not a second piece of content.
    assert!(!plan
        .content
        .iter()
        .any(|c| c.kind == "attack" && c.name == "Longsword"));
    assert_eq!(sword.from.len(), 2, "the item's row and the attack's row");

    let crossbow = &content(&plan, "item", "Light Crossbow").fields["attack"];
    assert_eq!(crossbow["reach"], Value::Null);
    assert_eq!(crossbow["range_normal"], json!(80));
    assert_eq!(crossbow["range_long"], json!(320));

    // A reshaped item is hashed again, by what it is without the
    // character's own numbers (spec 122 FR-011).
    let identity = sword.identity.as_ref().expect("an attack's identity");
    assert!(identity["attack"].get("to_hit").is_none());
    assert_eq!(identity["attack"]["reach"], json!(5));
    assert_eq!(
        sword.content_hash,
        thunderforge_sheet_import::content_hash("item", identity)
    );
}

#[test]
fn an_attack_with_nothing_to_ride_on_is_an_ability() {
    let plan = planned("fighter-5.pdf");
    let unarmed = content(&plan, "attack", "Unarmed Strike");
    assert_eq!(unarmed.target, ability("feature"));
    assert_eq!(
        unarmed.fields["attack"]["effects"],
        json!([
            { "effect_type": "ATTACK_ROLL", "formula": "1d20+6" },
            { "effect_type": "DAMAGE", "formula": "4" }
        ])
    );
    assert!(plan.unmapped.iter().all(|u| u.label != "Unarmed Strike"));

    let rogue = planned("rogue-4.pdf");
    let bow = content(&rogue, "attack", "Shortbow");
    assert_eq!(bow.target, ability("feature"));
    assert_eq!(bow.fields["attack"]["range_normal"], json!(80));
    assert!(content(&rogue, "item", "Shortsword").fields["attack"].is_object());
}

#[test]
fn a_cantrip_s_attack_rides_on_the_spell() {
    let plan = planned("fighter3-wizard2.pdf");
    let bolt = content(&plan, "spell", "Fire Bolt");
    assert_eq!(
        bolt.fields["attack"]["effects"][0]["formula"],
        json!("1d20+6")
    );
    assert_eq!(bolt.fields["attack"]["range_normal"], json!(120));
    assert!(!plan.content.iter().any(|c| c.kind == "attack"));

    // A save, not a roll to hit: no attack roll, and the save kept.
    let cleric = planned("cleric-7.pdf");
    let flame = &content(&cleric, "spell", "Sacred Flame").fields["attack"];
    assert_eq!(
        flame["effects"],
        json!([{ "effect_type": "DAMAGE", "formula": "2d8" }])
    );
    assert_eq!(flame["save_ability"], json!("dexterity"));
    assert_eq!(flame["save_dc"], json!(15));
}

#[test]
fn a_spell_two_classes_grant_is_one_change() {
    let mut sheet = reading("fighter3-wizard2.pdf");
    let mut again = sheet
        .content
        .iter()
        .find(|c| c.kind == "spell" && c.name.value.as_deref() == Some("Magic Missile"))
        .expect("the fixture has Magic Missile")
        .clone();
    again.link.granted_by = vec!["Sorcerer".to_string()];
    sheet.content.push(again);

    let plan = plan_onto(&sheet, &ActorSnapshot::default());
    let missiles: Vec<_> = plan
        .content
        .iter()
        .filter(|c| c.name == "Magic Missile")
        .collect();
    assert_eq!(missiles.len(), 1);
    assert_eq!(missiles[0].link.granted_by, ["Sorcerer", "Wizard"]);
}

#[test]
fn expertise_is_its_own_list_and_half_proficiency_is_a_note() {
    let plan = planned("rogue-4.pdf");
    let skills = ids(&new(&plan, "proficiency_data.skill_proficiencies"));
    assert!(skills.contains("stealth"), "{skills:?}");
    assert!(skills.contains("acrobatics"), "{skills:?}");
    assert!(!skills.contains("athletics"), "{skills:?}");
    assert_eq!(
        new(&plan, "proficiency_data.skill_expertise"),
        json!(["sleight_of_hand", "stealth"])
    );
    assert_eq!(new(&plan, "trait_data.size"), json!("small"));

    let mut bard = reading("rogue-4.pdf");
    bard.proficiencies
        .skills
        .insert("history".to_string(), Field::read(SkillMark::Half, None));
    let plan = plan_onto(&bard, &ActorSnapshot::default());
    assert!(!ids(&new(&plan, "proficiency_data.skill_proficiencies")).contains("history"));
    let half = plan
        .unmapped
        .iter()
        .find(|u| u.path == "proficiencies.skills.history")
        .expect("half proficiency is a note");
    assert_eq!(half.goes_to, "trait_data.notes");
}

#[test]
fn a_smudged_mark_is_uncertain_and_nothing_is_invented() {
    let plan = planned("uncertain-mark.pdf");
    let skills = plan
        .fields
        .iter()
        .find(|f| f.target == "proficiency_data.skill_proficiencies")
        .expect("skills are planned");
    assert_eq!(skills.certainty, PlanCertainty::Uncertain);
    assert!(skills
        .reason
        .as_deref()
        .is_some_and(|r| r.contains("Athletics")));
    let value = skills.new.as_ref().expect("the other skills are read");
    assert!(!ids(value).contains("athletics"), "{value}");
}

/// The ids in a planned list. Anything but a list of strings fails.
fn ids(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list of ids, not {value}"))
        .iter()
        .map(|id| id.as_str().expect("an id").to_string())
        .collect()
}

/// An actor that already holds proficiencies, in `skills` and `saves`.
fn holding(skills: Value, saves: Value) -> ActorSnapshot {
    let mut current = ActorSnapshot {
        is_reimport: true,
        ..ActorSnapshot::default()
    };
    current
        .values
        .insert("proficiency_data.skill_proficiencies".to_string(), skills);
    current.values.insert(
        "proficiency_data.saving_throw_proficiencies".to_string(),
        saves,
    );
    current
}

/// Spec 119 T089: a mark the reader could not tell keeps what the actor
/// holds, whether it holds a list or the object an earlier import wrote.
#[test]
fn a_smudged_mark_keeps_what_the_actor_holds_in_either_shape() {
    for held in [
        json!(["athletics"]),
        json!({ "athletics": true, "stealth": false }),
    ] {
        let current = holding(held.clone(), json!([]));
        let plan = plan_onto(&reading("uncertain-mark.pdf"), &current);
        let skills = new(&plan, "proficiency_data.skill_proficiencies");
        assert!(ids(&skills).contains("athletics"), "{held} -> {skills}");
    }
}

/// Spec 119 T089: an actor an earlier import gave the object form is given
/// the list on a re-import, and the review shows that as a change.
#[test]
fn a_reimport_over_the_object_form_plans_the_list() {
    let current = holding(
        json!({ "athletics": true, "intimidation": true, "perception": true,
                "survival": true, "stealth": false }),
        json!({ "strength": true, "constitution": true, "wisdom": false }),
    );
    let plan = plan_onto(&reading("fighter-5.pdf"), &current);
    for (target, list) in [
        (
            "proficiency_data.skill_proficiencies",
            json!(["athletics", "intimidation", "perception", "survival"]),
        ),
        (
            "proficiency_data.saving_throw_proficiencies",
            json!(["constitution", "strength"]),
        ),
    ] {
        let change = field(&plan, target);
        assert_eq!(change.new.as_ref(), Some(&list), "{target}");
        assert_eq!(change.old.as_ref(), current.values.get(target), "{target}");
    }
}

/// Spec 119 T089: the same proficiencies in another order are the same
/// proficiencies, not a change to review.
#[test]
fn a_reimport_holding_the_same_ids_in_another_order_is_identical() {
    let current = holding(
        json!(["survival", "perception", "intimidation", "athletics"]),
        json!(["strength", "constitution"]),
    );
    let plan = plan_onto(&reading("fighter-5.pdf"), &current);
    for target in [
        "proficiency_data.skill_proficiencies",
        "proficiency_data.saving_throw_proficiencies",
    ] {
        assert!(
            plan.fields.iter().all(|f| f.target != target),
            "{target} is planned as a change"
        );
    }
}

/// What `declared_values.rs` hands a rule from one actor's slots: numbers,
/// text, booleans and lists of strings, and no JSON object.
fn stored_values(slots: &Map<String, Value>) -> DeclaredValues {
    let mut values = Vec::new();
    for slot in slots.values() {
        for (field, raw) in slot.as_object().into_iter().flatten() {
            let value = match raw {
                Value::Bool(b) => DeclaredValueKind::Boolean(*b),
                Value::String(s) => DeclaredValueKind::Text(s.clone()),
                Value::Number(n) => match n.as_i64().and_then(|v| i32::try_from(v).ok()) {
                    Some(int) => DeclaredValueKind::Integer(int),
                    None => continue,
                },
                Value::Array(items) => DeclaredValueKind::List(
                    items
                        .iter()
                        .filter_map(|i| i.as_str().map(str::to_string))
                        .collect(),
                ),
                _ => continue,
            };
            values.push(DeclaredValue {
                id: field.clone(),
                label: field.clone(),
                abbreviation: None,
                value,
                group: None,
                group_label: None,
                headline: false,
                origin: Origin::Stored,
            });
        }
    }
    DeclaredValues::new(values)
}

/// Spec 119 T089, the pilot's defect: an imported Wizard 11 / Cleric 1
/// (proficiency +4, Intelligence 20) derived an Intelligence save of +5 and
/// left Perception unproficient, because the import wrote proficiencies in a
/// shape the rules never see. Derived from what an apply writes, each save
/// and skill is now the number the sheet printed.
#[test]
fn an_imported_actor_derives_its_saves_and_skills_with_proficiency() {
    let rules = crate::rules::DnD5eRules::from_manifest(&manifest());
    for file in ["wizard11-cleric1.pdf", "rogue-4.pdf", "fighter-5.pdf"] {
        let sheet = reading(file);
        let derived = rules.derive(&stored_values(&written(&planned(file))));
        let value = |id: &str| {
            derived
                .iter()
                .find(|v| v.id == id)
                .and_then(|v| v.value.as_integer())
                .unwrap_or_else(|| panic!("{file}: no {id}"))
        };
        let mut compared = 0;
        for (key, printed) in &sheet.derived {
            let Some(printed) = printed.value else {
                continue;
            };
            let id = if let Some(ability) = key.strip_prefix("save.") {
                let full = super::ability_name(ability).expect("a save's ability");
                format!("save{}{}", full[..1].to_uppercase(), &full[1..])
            } else if let Some(skill) = key.strip_prefix("skill.") {
                skill.split('_').fold(String::from("skill"), |id, word| {
                    id + &word[..1].to_uppercase() + &word[1..]
                })
            } else if key == "passive.perception" {
                "passivePerception".to_string()
            } else {
                continue;
            };
            assert_eq!(value(&id), printed, "{file}: {id}");
            compared += 1;
        }
        assert!(compared >= 6 + 18, "{file}: only {compared} compared");
    }
    // The pilot's own numbers, by name.
    let wizard = rules.derive(&stored_values(&written(&planned("wizard11-cleric1.pdf"))));
    let of = |id: &str| {
        wizard
            .iter()
            .find(|v| v.id == id)
            .and_then(|v| v.value.as_integer())
    };
    assert_eq!(of("saveIntelligence"), Some(9));
    assert_eq!(of("skillArcana"), Some(9));
    assert_eq!(of("skillHistory"), Some(13), "expertise doubles");
}

/// The fixture the review e2e reads (T051): a misprinted score to correct,
/// and a printed Perception the rules disagree with.
#[test]
fn the_review_fixture_has_a_score_to_correct_and_a_cross_check() {
    let plan = planned("review-checks.pdf");
    let strength = plan
        .fields
        .iter()
        .find(|f| f.path == "abilities.str")
        .expect("strength is planned");
    assert_eq!(strength.certainty, PlanCertainty::Uncertain);
    assert_eq!(strength.new, None);
    assert!(strength.reason.as_deref().is_some_and(|r| r.contains("l6")));
    let checks: Vec<(&str, &Value, &Value)> = plan
        .cross_checks
        .iter()
        .map(|c| (c.path.as_str(), &c.sheet, &c.derived))
        .collect();
    assert_eq!(
        checks,
        [("derived.skill.perception", &json!(6), &json!(4))],
        "only Perception disagrees"
    );
}

#[test]
fn a_warforged_s_poison_is_a_resistance() {
    let plan = planned("warforged-defences.pdf");
    assert_eq!(new(&plan, "trait_data.resistances"), json!(["poison"]));
    // Immune to disease has no field: it is unmapped, and goes to the notes.
    let disease = plan
        .unmapped
        .iter()
        .find(|u| u.value.as_str().is_some_and(|v| v.contains("Disease")))
        .expect("disease immunity is unmapped");
    assert_eq!(disease.goes_to, "trait_data.notes");
}

#[test]
fn a_printed_number_the_rules_disagree_with_makes_its_base_uncertain() {
    // The fixtures print what the rules give: nothing to flag.
    for file in SHEETS {
        assert!(planned(file).cross_checks.is_empty(), "{file}");
    }

    let mut sheet = reading("fighter3-wizard2.pdf");
    sheet
        .derived
        .insert("proficiency_bonus".to_string(), Field::read(4, None));
    sheet
        .derived
        .insert("modifier.str".to_string(), Field::read(5, None));
    let plan = plan_onto(&sheet, &ActorSnapshot::default());
    let paths: Vec<&str> = plan.cross_checks.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["derived.modifier.str", "derived.proficiency_bonus"]);
    for path in ["classes", "abilities.str"] {
        let field = plan.fields.iter().find(|f| f.path == path).expect(path);
        assert_eq!(field.certainty, PlanCertainty::Uncertain, "{path}");
    }
}

#[test]
fn a_printed_perception_the_rules_disagree_with_shows_both_numbers() {
    let mut sheet = reading("fighter3-wizard2.pdf");
    let printed = sheet.derived["skill.perception"]
        .value
        .expect("perception is printed");
    sheet.derived.insert(
        "skill.perception".to_string(),
        Field::read(printed + 2, None),
    );
    let plan = plan_onto(&sheet, &ActorSnapshot::default());
    let check = plan
        .cross_checks
        .iter()
        .find(|c| c.path == "derived.skill.perception")
        .expect("perception is cross-checked");
    assert_eq!(check.sheet, json!(printed + 2));
    assert_eq!(check.derived, json!(printed));
    let marks = plan
        .fields
        .iter()
        .find(|f| f.path == "proficiencies.skills")
        .expect("the skill marks are planned");
    assert_eq!(marks.certainty, PlanCertainty::Uncertain);
    let reason = marks.reason.as_deref().unwrap_or_default();
    assert!(reason.contains(&(printed + 2).to_string()) && reason.contains(&printed.to_string()));
    // A derived value is never written.
    assert!(plan.fields.iter().all(|f| !f.path.starts_with("derived.")));
}

#[test]
fn perception_counts_half_proficiency_and_expertise() {
    for (mark, times_two) in [
        (SkillMark::None, 0),
        (SkillMark::Half, 1),
        (SkillMark::Proficient, 2),
        (SkillMark::Expertise, 4),
    ] {
        let mut sheet = reading("fighter-5.pdf");
        sheet
            .proficiencies
            .skills
            .insert("perception".to_string(), Field::read(mark, None));
        let wis = crate::rules::ability_modifier(sheet.abilities["wis"].value.expect("wis"));
        // Fighter 5: proficiency bonus +3, half of it rounded down.
        let expected = wis + (3 * times_two) / 2;
        sheet
            .derived
            .insert("skill.perception".to_string(), Field::read(expected, None));
        let plan = plan_onto(&sheet, &ActorSnapshot::default());
        assert!(
            plan.cross_checks
                .iter()
                .all(|c| c.path != "derived.skill.perception"),
            "{mark:?}"
        );
    }
}

#[test]
fn a_reimport_keeps_play_state() {
    let mut current = ActorSnapshot {
        is_reimport: true,
        ..ActorSnapshot::default()
    };
    current
        .values
        .insert("resource_data.temporary_hp".to_string(), json!(7));
    let plan = plan_onto(&reading("fighter-5.pdf"), &current);
    let temp = plan
        .fields
        .iter()
        .find(|f| f.target == "resource_data.temporary_hp")
        .expect("temporary hit points are planned");
    assert!(temp.play_state);
    assert!(plan
        .kept_in_play
        .iter()
        .any(|k| k.target == "resource_data.temporary_hp"));
}

#[test]
fn every_sheet_plans_to_data_the_pack_s_validators_take() {
    for file in SHEETS {
        let plan = planned(file);
        let slots = written(&plan);
        let empty = json!({});
        let slot = |name: &str| slots.get(name).unwrap_or(&empty).clone();
        let checks: [(&str, fn(&Value) -> Result<(), crate::ValidationError>); 5] = [
            ("ability_data", validate_ability_data),
            ("resource_data", validate_resource_data),
            ("proficiency_data", validate_proficiency_data),
            ("trait_data", validate_trait_data),
            ("spell_data", validate_spell_data),
        ];
        for (name, validate) in checks {
            if let Err(error) = validate(&slot(name)) {
                panic!("{file}: {name}: {}: {}", error.field, error.message);
            }
        }
    }
}

#[test]
fn the_hook_over_json_is_the_hook() {
    let sheet = reading("cleric-7.pdf");
    let current = ActorSnapshot::default();
    let bare = plan(
        &mapping(),
        None,
        &sheet,
        &Corrections::new(),
        &current,
        &EmptyWorld,
    );
    let mut typed = bare.clone();
    refine(&sheet, &current, &mut typed);
    let mut over_json = serde_json::to_value(&bare).expect("a plan serialises");
    refine_json(
        &serde_json::to_value(&sheet).expect("a reading serialises"),
        &serde_json::to_value(&current).expect("a snapshot serialises"),
        &mut over_json,
    );
    let over_json: ImportPlan = serde_json::from_value(over_json).expect("a plan comes back");
    assert_eq!(over_json, typed);
}

#[test]
fn the_slot_reads_sheets_and_names_each_refusal() {
    let reader = SHEET_IMPORT
        .reader("ddb-pdf")
        .expect("the slot has ddb-pdf");
    assert_eq!(reader.version(), thunderforge_system_dnd5e_sheet::VERSION);
    let json = reader.read(&bytes("fighter-5.pdf")).expect("a sheet reads");
    let back: ImportedCharacter = serde_json::from_str(&json).expect("a reading");
    assert_eq!(back, reading("fighter-5.pdf"));

    let code = |bytes: &[u8]| reader.read(bytes).expect_err("refused").code;
    assert_eq!(code(&bytes("not-a-ddb-sheet.pdf")), "SHEET_NOT_RECOGNISED");
    assert_eq!(code(b"not a pdf at all"), "SHEET_UNREADABLE");
    assert_eq!(code(&vec![b' '; 10 * 1024 * 1024 + 1]), "SHEET_TOO_LARGE");
    assert!(SHEET_IMPORT.refine.is_some());

    let contributed =
        thunderforge_canvas_core::system_contribution::contribution_for(crate::SYSTEM_ID)
            .expect("5e contributes");
    assert!(contributed
        .sheet_import
        .and_then(|import| import.reader("ddb-pdf"))
        .is_some());
}

// --- spec 119 ----------------------------------------------------------------

/// FR-031: a re-import keeps the table's current hit points, assumed nothing.
#[test]
fn a_reimport_assumes_nothing_about_current_hit_points() {
    let mut current = ActorSnapshot {
        is_reimport: true,
        ..ActorSnapshot::default()
    };
    current
        .values
        .insert("resource_data.current_hp".to_string(), json!(12));
    let plan = plan_onto(&reading("fighter-5.pdf"), &current);
    let hp = plan
        .fields
        .iter()
        .find(|f| f.target == "resource_data.current_hp");
    assert!(
        hp.is_none_or(|f| f.certainty == PlanCertainty::Unread && f.new.is_none()),
        "{hp:?}"
    );
}

/// FR-030, FR-032, FR-001: milestone levelling, saving throw modifiers under
/// the pack's names, and the first class's subclass from its choice.
#[test]
fn the_whole_sheet_lands_where_5e_keeps_it() {
    let plan = planned("wizard11-cleric1.pdf");
    assert_eq!(new(&plan, "trait_data.advancement"), json!("milestone"));
    assert!(
        plan.fields
            .iter()
            .all(|f| f.target != "trait_data.experience" || f.new.is_none()),
        "milestone leaves experience points alone"
    );
    assert_eq!(
        new(&plan, "proficiency_data.saving_throw_modifiers"),
        json!([{
            "mode": "advantage",
            "ability": "constitution",
            "condition": "to maintain Concentration",
        }])
    );
    assert_eq!(
        new(&plan, "trait_data.subclass"),
        json!("Chronurgy Magic (EGtW)")
    );
    assert_eq!(new(&plan, "resource_data.current_hp"), json!(75));
    let order = content(&plan, "feature", "Divine Order");
    assert_eq!(order.link.choice.as_deref(), Some("Protector"));
    assert_eq!(content(&plan, "item", "Dagger").link.quantity, Some(2));
}

/// Spec 126: what the import carries as rules the world runs.
#[path = "sheet_import_rules_tests.rs"]
mod rules;
