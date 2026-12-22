//! Bringing a D&D Beyond character in (spec 048, contracts/sheet-mapping-5e.md).
//!
//! The declaration under `sheetImport` in `system.json` says where each read
//! value lands. This module is the rest:
//!
//! * the slot the host runs: the `ddb-pdf` reader over bytes, with each
//!   refusal named by its error code;
//! * the refine hook, for what a declaration cannot say: a level that is the
//!   sum of the classes, hit dice folded into the sheet's string, skill marks
//!   turned into proficiency and expertise, the pack's own ability names, and
//!   an attack row that is an item's, a spell's, or an ability of its own.
//!
//! The hook writes through [`ImportPlan::set_field`], so a value the actor
//! already holds is identical rather than a change, exactly as the planner
//! decides for a declared field.

use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use thunderforge_canvas_core::sheet_import::{SheetImport, SheetReadFailure, SheetReaderHandle};
use thunderforge_pdf::{Document, Limits};
use thunderforge_sheet_import::plan::Unmapped;
use thunderforge_sheet_import::{
    ActorSnapshot, ContentTarget, FieldChange, ImportPlan, ImportedCharacter, PlanCertainty,
    ReadError, SheetReader, SkillMark,
};
use thunderforge_system_dnd5e_sheet::DdbPdf;

/// What this pack contributes to bringing a character in.
pub static SHEET_IMPORT: SheetImport = SheetImport {
    readers: &[&DDB_PDF],
    refine: Some(refine_json),
};

/// Where a value with no field of its own goes: the declaration's `notes`.
const NOTES: &str = "trait_data.notes";

/// The sheet's short ability names and this pack's.
const ABILITIES: [(&str, &str); 6] = [
    ("str", "strength"),
    ("dex", "dexterity"),
    ("con", "constitution"),
    ("int", "intelligence"),
    ("wis", "wisdom"),
    ("cha", "charisma"),
];

fn ability_name(short: &str) -> Option<&'static str> {
    ABILITIES
        .iter()
        .find(|(s, full)| *s == short || *full == short)
        .map(|(_, full)| *full)
}

struct DdbPdfHandle;

static DDB_PDF: DdbPdfHandle = DdbPdfHandle;

impl SheetReaderHandle for DdbPdfHandle {
    fn id(&self) -> &'static str {
        DdbPdf.id()
    }

    fn version(&self) -> &'static str {
        DdbPdf.version()
    }

    fn read(&self, bytes: &[u8]) -> Result<String, SheetReadFailure> {
        let doc = Document::from_bytes_bounded(bytes, Limits::default())
            .map_err(|error| failure(ReadError::Pdf(error)))?;
        let reading = DdbPdf.read(&doc).map_err(failure)?;
        serde_json::to_string(&reading).map_err(|e| SheetReadFailure {
            code: "SHEET_UNREADABLE",
            message: format!("The reading could not be written: {e}."),
        })
    }
}

/// The code and the sentence a player reads, the same ones the browser's
/// reader answers with.
fn failure(error: ReadError) -> SheetReadFailure {
    SheetReadFailure {
        code: error.code(),
        message: error.sentence(),
    }
}

/// The hook as the host's slot holds it: over JSON. A value that does not
/// parse leaves the plan as it is.
pub fn refine_json(reading: &Value, current: &Value, plan: &mut Value) {
    let parsed = (
        serde_json::from_value::<ImportedCharacter>(reading.clone()),
        serde_json::from_value::<ActorSnapshot>(current.clone()),
        serde_json::from_value::<ImportPlan>(plan.clone()),
    );
    if let (Ok(reading), Ok(current), Ok(mut refined)) = parsed {
        refine(&reading, &current, &mut refined);
        if let Ok(value) = serde_json::to_value(&refined) {
            *plan = value;
        }
    }
}

/// 5e's last word on a plan (contracts/sheet-mapping-5e.md, "Refine hook
/// rules").
pub fn refine(reading: &ImportedCharacter, current: &ActorSnapshot, plan: &mut ImportPlan) {
    size(current, plan);
    classes(current, plan);
    hit_dice(current, plan);
    skills(current, plan);
    saves(current, plan);
    save_modifiers(current, plan);
    current_hp(current, plan);
    spellcasting(current, plan);
    spell_slots(current, plan);
    pact_slots(current, plan);
    attacks(plan);
    spell_saves(plan);
    character_text(plan);
    identities(plan);
    rage(reading, plan);
    cross_checks(reading, plan);
}

/// A change to `target` that comes from the same part of the sheet as `from`
/// and is as sure as it.
fn alongside(from: &FieldChange, target: &str, new: Value) -> FieldChange {
    FieldChange {
        path: from.path.clone(),
        target: target.to_string(),
        old: None,
        new: Some(new),
        certainty: from.certainty,
        reason: from.reason.clone(),
        source: from.source.clone(),
        play_state: false,
    }
}

fn current_object(current: &ActorSnapshot, target: &str) -> Map<String, Value> {
    current
        .values
        .get(target)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn note(plan: &mut ImportPlan, path: String, label: String, value: Value) {
    plan.unmapped.push(Unmapped {
        path,
        label,
        value,
        goes_to: NOTES.to_string(),
    });
}

/// The sheet prints "Medium"; the pack's sizes are lower case. A size the
/// pack does not declare is kept in the notes rather than refused.
fn size(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let Some(mut change) = plan.take_field("trait_data.size") else {
        return;
    };
    if let Some(Value::String(printed)) = change.new.clone() {
        let id = printed.trim().to_lowercase();
        if !crate::validators::declared_size_ids().contains(&id) {
            note(
                plan,
                change.path.clone(),
                "Size".to_string(),
                json!(printed),
            );
            return;
        }
        change.new = Some(json!(id));
    }
    plan.set_field(current, change);
}

/// Rule 1: `level` is the sum of the classes, and `class` and `subclass` are
/// the first class's. Each class's hit die is the pack's "d10".
fn classes(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let Some(mut change) = plan.take_field("trait_data.classes") else {
        return;
    };
    if let Some(Value::Array(items)) = change.new.as_mut() {
        for item in items.iter_mut() {
            if let Some(sides) = item.get("hit_die").and_then(Value::as_i64) {
                item["hit_die"] = json!(format!("d{sides}"));
            }
        }
    }
    let items = change.new.clone();
    plan.set_field(current, change.clone());
    let Some(Value::Array(items)) = items else {
        return;
    };
    let levels: Option<Vec<i64>> = items
        .iter()
        .map(|item| item.get("level").and_then(Value::as_i64))
        .collect();
    if let Some(levels) = levels.filter(|levels| !levels.is_empty()) {
        let level = json!(levels.iter().sum::<i64>());
        plan.set_field(current, alongside(&change, "trait_data.level", level));
    }
    let Some(first) = items.first() else {
        return;
    };
    for (key, target) in [
        ("name", "trait_data.class"),
        ("subclass", "trait_data.subclass"),
    ] {
        if let Some(value) = first.get(key).filter(|v| v.is_string()) {
            plan.set_field(current, alongside(&change, target, value.clone()));
        }
    }
}

/// The reason spent hit dice are planned as none (spec 119, T086).
pub const ASSUMED_NONE_USED: &str = "Assumed none used: the sheet doesn't record spent hit dice.";

/// Rule 2: the pools take the pack's die names, used dice are the table's,
/// and the pools fold into the sheet's string, largest die first.
///
/// Spec 119 T086: D&D Beyond prints no spent hit dice. A die the table holds
/// keeps its used count (play state); one it does not is planned as none
/// used, an assumption shown as uncertain, as FR-031's full hit points are.
fn hit_dice(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let target = "resource_data.hit_dice_pools";
    let Some(mut change) = plan.take_field(target) else {
        return;
    };
    let before: Vec<Value> = current
        .values
        .get(target)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let used_before = |die: &str| {
        before
            .iter()
            .find(|pool| pool["die"] == die)
            .and_then(|pool| pool["used"].as_i64())
    };
    let mut assumed = false;
    if let Some(Value::Array(pools)) = change.new.as_mut() {
        for pool in pools.iter_mut() {
            if let Some(sides) = pool.get("die").and_then(Value::as_i64) {
                pool["die"] = json!(format!("d{sides}"));
            }
            let die = pool["die"].as_str().unwrap_or_default().to_string();
            let printed = pool.get("used").and_then(Value::as_i64);
            // Spent dice are play state: a re-import keeps the table's.
            let used = match (current.is_reimport, used_before(&die), printed) {
                (true, Some(table), _) => table,
                (_, _, Some(printed)) => printed,
                (_, Some(table), None) => table,
                (_, None, None) => {
                    assumed = true;
                    0
                }
            };
            pool["used"] = json!(used);
        }
    }
    let pools = change.new.clone();
    // The dice are as sure as the sheet; the spent count is the assumption.
    let read_dice = change.clone();
    if assumed && change.certainty == PlanCertainty::Read {
        change.certainty = PlanCertainty::Uncertain;
        change.reason = Some(ASSUMED_NONE_USED.to_string());
    }
    plan.set_field(current, change.clone());
    let Some(Value::Array(pools)) = pools else {
        return;
    };
    let mut dice: Vec<(i64, i64, String)> = pools
        .iter()
        .filter_map(|pool| {
            let die = pool["die"].as_str()?;
            let sides = die.strip_prefix('d')?.parse().ok()?;
            Some((sides, pool["total"].as_i64()?, die.to_string()))
        })
        .collect();
    dice.sort_by_key(|die| std::cmp::Reverse(die.0));
    let folded: Vec<String> = dice
        .iter()
        .map(|(_, total, die)| format!("{total}{die}"))
        .collect();
    let used: i64 = pools.iter().filter_map(|p| p["used"].as_i64()).sum();
    plan.set_field(
        current,
        alongside(
            &read_dice,
            "resource_data.hit_dice",
            json!(folded.join(" + ")),
        ),
    );
    plan.set_field(
        current,
        alongside(&change, "resource_data.hit_dice_used", json!(used)),
    );
}

/// The ids the actor holds proficiency in at `target`: a list of ids, the
/// shape the sheet, the stat blocks and the rules use, or the object of
/// booleans an import before spec 119 T089 wrote, read as the ids marked
/// true.
fn held_ids(current: &ActorSnapshot, target: &str) -> BTreeSet<String> {
    match current.values.get(target) {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::Object(flags)) => flags
            .iter()
            .filter(|(_, held)| held.as_bool() == Some(true))
            .map(|(id, _)| id.clone())
            .collect(),
        _ => BTreeSet::new(),
    }
}

/// `ids` as the list the actor keeps. The same ids the actor already holds
/// as a list are its own list, in its own order, so a re-import that
/// changes nothing shows nothing; otherwise they are sorted.
fn id_list(current: &ActorSnapshot, target: &str, ids: BTreeSet<String>) -> Value {
    match current.values.get(target) {
        Some(held @ Value::Array(_)) if held_ids(current, target) == ids => held.clone(),
        _ => json!(ids.into_iter().collect::<Vec<_>>()),
    }
}

/// A mark becomes proficiency, and expertise its own list; both are lists
/// of skill ids (spec 119 T089). Half proficiency (Jack of All Trades) is
/// not held: it is a note, and the feature that grants it arrives as
/// content. A mark the reader could not tell keeps what the actor has, and
/// invents nothing.
fn skills(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let target = "proficiency_data.skill_proficiencies";
    let expertise_target = "proficiency_data.skill_expertise";
    let Some(mut change) = plan.take_field(target) else {
        return;
    };
    let Some(Value::Object(marks)) = change.new.clone() else {
        plan.set_field(current, change);
        return;
    };
    let before = held_ids(current, target);
    let expert_before = held_ids(current, expertise_target);

    let mut skills = BTreeSet::new();
    let mut expertise = BTreeSet::new();
    for (skill, mark) in marks {
        match mark.as_str() {
            Some("none") => {}
            Some("half") => {
                let label = format!("Half proficiency: {}", skill.replace('_', " "));
                note(
                    plan,
                    format!("{}.{skill}", change.path),
                    label,
                    json!("half"),
                );
            }
            Some("proficient") => {
                skills.insert(skill);
            }
            Some("expertise") => {
                skills.insert(skill.clone());
                expertise.insert(skill);
            }
            _ => {
                if before.contains(&skill) {
                    skills.insert(skill.clone());
                }
                if expert_before.contains(&skill) {
                    expertise.insert(skill);
                }
            }
        }
    }
    change.new = Some(id_list(current, target, skills));
    plan.set_field(current, change.clone());
    let expertise = id_list(current, expertise_target, expertise);
    plan.set_field(current, alongside(&change, expertise_target, expertise));
}

/// Saves as the list of the pack's ability names the actor is proficient
/// in (spec 119 T089). A mark the reader could not tell keeps what the
/// actor has.
fn saves(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let target = "proficiency_data.saving_throw_proficiencies";
    let Some(mut change) = plan.take_field(target) else {
        return;
    };
    if let Some(Value::Object(marks)) = change.new.as_ref() {
        let before = held_ids(current, target);
        let mut saves = BTreeSet::new();
        for (short, full) in ABILITIES {
            let mark = marks
                .get(short)
                .or_else(|| marks.get(full))
                .and_then(Value::as_bool);
            let held = match mark {
                Some(proficient) => proficient,
                None => before.contains(full),
            };
            if held {
                saves.insert(full.to_string());
            }
        }
        change.new = Some(id_list(current, target, saves));
    }
    plan.set_field(current, change);
}

/// Spec 119 FR-032: saving throw modifiers under the pack's ability names
/// ("constitution", or "all"). One whose ability the pack has no name for
/// is left out.
fn save_modifiers(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let Some(mut change) = plan.take_field("proficiency_data.saving_throw_modifiers") else {
        return;
    };
    if let Some(Value::Array(items)) = change.new.as_ref() {
        let renamed: Vec<Value> = items
            .iter()
            .filter_map(|item| {
                let ability = item.get("ability")?.as_str()?;
                let ability = match ability {
                    "all" => "all",
                    other => ability_name(other)?,
                };
                let mut out = Map::new();
                out.insert("mode".into(), item.get("mode")?.clone());
                out.insert("ability".into(), json!(ability));
                if let Some(amount) = item.get("amount").filter(|a| a.is_i64()) {
                    out.insert("amount".into(), amount.clone());
                }
                let condition = item.get("condition").and_then(Value::as_str).unwrap_or("");
                out.insert("condition".into(), json!(condition));
                Some(Value::Object(out))
            })
            .collect();
        change.new = Some(Value::Array(renamed));
    }
    plan.set_field(current, change);
}

/// The reason a first import's current hit points are the maximum.
pub const ASSUMED_FULL: &str = "Assumed full: the sheet leaves current hit points blank.";

/// Spec 119 FR-031: D&D Beyond prints current hit points blank. On a first
/// import that is full health, shown as an assumption the person can
/// correct; on a re-import current hit points stay the table's.
fn current_hp(current: &ActorSnapshot, plan: &mut ImportPlan) {
    if current.is_reimport {
        return;
    }
    let max = plan
        .fields
        .iter()
        .find(|f| f.target == "resource_data.max_hp")
        .and_then(|f| f.new.clone())
        .or_else(|| current.values.get("resource_data.max_hp").cloned())
        .filter(Value::is_i64);
    let Some(max) = max else {
        return;
    };
    let Some(mut change) = plan.take_field("resource_data.current_hp") else {
        return;
    };
    if change.certainty == PlanCertainty::Unread {
        change.new = Some(max);
        change.certainty = PlanCertainty::Uncertain;
        change.reason = Some(ASSUMED_FULL.to_string());
    }
    plan.set_field(current, change);
}

/// One entry per casting class, and the first is the actor's own.
fn spellcasting(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let Some(mut change) = plan.take_field("spell_data.spellcasting_classes") else {
        return;
    };
    if let Some(Value::Array(items)) = change.new.as_mut() {
        for item in items.iter_mut() {
            let mut kept = Map::new();
            for key in ["class", "ability", "save_dc", "attack_bonus"] {
                if let Some(value) = item.get(key).filter(|v| !v.is_null()) {
                    kept.insert(key.to_string(), value.clone());
                }
            }
            if let Some(full) = kept
                .get("ability")
                .and_then(Value::as_str)
                .and_then(ability_name)
            {
                kept.insert("ability".to_string(), json!(full));
            }
            *item = Value::Object(kept);
        }
    }
    let first = change.new.as_ref().and_then(|items| items.get(0)).cloned();
    plan.set_field(current, change.clone());
    let Some(first) = first else {
        return;
    };
    for (key, target) in [
        ("ability", "spell_data.spellcasting_ability"),
        ("save_dc", "spell_data.spell_save_dc"),
        ("attack_bonus", "spell_data.spell_attack_bonus"),
    ] {
        if let Some(value) = first.get(key) {
            plan.set_field(current, alongside(&change, target, value.clone()));
        }
    }
}

/// The sheet's slots by level ("1") become the pack's ("level_1"). The sheet
/// lists every level it has, so the sheet's slots are the whole of them.
fn spell_slots(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let target = "spell_data.spell_slots";
    let Some(mut change) = plan.take_field(target) else {
        return;
    };
    // The planner composes the numbered leaves as a list, with the level as
    // the index; a reading built by hand may still be an object.
    let printed: Option<Vec<(String, Value)>> = match change.new.as_ref() {
        Some(Value::Object(printed)) => Some(
            printed
                .iter()
                .map(|(level, count)| (level.clone(), count.clone()))
                .collect(),
        ),
        Some(Value::Array(printed)) => Some(
            printed
                .iter()
                .enumerate()
                .skip(1)
                .map(|(level, count)| (level.to_string(), count.clone()))
                .collect(),
        ),
        _ => None,
    };
    if let Some(printed) = printed {
        let before = current_object(current, target);
        let mut slots = Map::new();
        for (level, count) in printed {
            if level.parse::<u8>().is_err() {
                continue;
            }
            let key = format!("level_{level}");
            match (count.is_null(), before.get(&key)) {
                (false, _) => {
                    slots.insert(key, count);
                }
                (true, Some(held)) => {
                    slots.insert(key, held.clone());
                }
                (true, None) => {}
            }
        }
        change.new = Some(Value::Object(slots));
    }
    plan.set_field(current, change);
}

/// A Warlock's slots; how many are spent is the table's.
fn pact_slots(current: &ActorSnapshot, plan: &mut ImportPlan) {
    let target = "spell_data.pact_slots";
    let Some(mut change) = plan.take_field(target) else {
        return;
    };
    if let Some(Value::Object(slots)) = change.new.as_mut() {
        let used = current_object(current, target)
            .get("used")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        slots.insert("used".to_string(), json!(used));
    }
    plan.set_field(current, change);
}

/// Rule 3: an attack row rides on the equipment item of the same name, or
/// else on another piece of content of that name (a cantrip's row is the
/// spell's). With nothing to ride on it is an ability of its own. Either way
/// it carries spec 046's attack: the effects the attack flow rolls, and its
/// reach or ranges.
fn attacks(plan: &mut ImportPlan) {
    let (rows, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut plan.content)
        .into_iter()
        .partition(|change| change.kind == "attack" && !change.removed);
    plan.content = rest;
    for mut row in rows {
        let named = |kind: Option<&str>| {
            plan.content.iter().position(|c| {
                !c.removed
                    && c.normalised == row.normalised
                    && kind.map_or(c.kind != "attack", |kind| c.kind == kind)
            })
        };
        let host = named(Some("item")).or_else(|| named(None));
        let range = host
            .and_then(|i| plan.content[i].fields.get("range"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let attack = attack(&row.fields, range.as_deref());
        match host {
            Some(index) => {
                let host = &mut plan.content[index];
                // Spec 122 FR-010: the numbers are this character's, kept
                // with its link; the piece keeps them too, as what the world
                // rolls for anyone with none of their own.
                host.link.attack = Some(attack.clone());
                set_attack(&mut host.fields, attack);
                host.from.extend(row.from);
            }
            None => {
                row.target = ContentTarget::Ability {
                    vocabulary: "feature".to_string(),
                };
                row.link.attack = Some(attack.clone());
                set_attack(&mut row.fields, attack);
                plan.content.push(row);
            }
        }
    }
}

fn set_attack(fields: &mut Value, attack: Value) {
    if !fields.is_object() {
        *fields = Value::Object(Map::new());
    }
    fields["attack"] = attack;
}

/// An attack row as spec 046 holds an attack, the way `stat_blocks.rs` maps
/// a monster's: the printed to-hit as an `ATTACK_ROLL` effect, the printed
/// damage as a `DAMAGE` effect, and reach 5 unless the row (or the spell it
/// rides on) gives a range. The printed numbers are kept beside them.
fn attack(row: &Value, spell_range: Option<&str>) -> Value {
    let to_hit = row.get("to_hit").and_then(Value::as_i64);
    let damage = row.get("damage").and_then(Value::as_str);
    let notes = row.get("notes").and_then(Value::as_str).unwrap_or_default();

    let mut effects = Vec::new();
    if let Some(bonus) = to_hit {
        effects.push(json!({ "effect_type": "ATTACK_ROLL", "formula": format!("1d20{bonus:+}") }));
    }
    if let Some(damage) = damage {
        effects.push(json!({ "effect_type": "DAMAGE", "formula": damage }));
    }

    let (reach, ranges) = if let Some(ranges) = parenthesised_range(notes, "Thrown") {
        (Some(5), Some(ranges))
    } else if let Some(ranges) = parenthesised_range(notes, "Range") {
        (None, Some(ranges))
    } else if let Some(feet) = spell_range.and_then(feet) {
        (None, Some((feet, feet)))
    } else {
        (Some(5), None)
    };

    json!({
        "to_hit": to_hit,
        "damage": damage,
        "damage_type": row.get("damage_type"),
        "notes": (!notes.is_empty()).then_some(notes),
        "effects": effects,
        "reach": reach,
        "range_normal": ranges.map(|r| r.0),
        "range_long": ranges.map(|r| r.1),
        "save_ability": row.get("save_ability").and_then(Value::as_str).and_then(ability_name),
        "save_dc": row.get("save_dc"),
        "rules": save_rules(
            row.get("save_ability").and_then(Value::as_str).and_then(ability_name),
            row.get("save_dc"),
        ),
    })
}

/// Spec 126 T045 (R8): a printed save as rules the world runs — its ability
/// and fixed DC. What a failure or a success does is the spell's text, left
/// as a ruling until that text is read for more (the coverage phrases).
fn save_rules(ability: Option<&str>, dc: Option<&Value>) -> Value {
    let (Some(ability), Some(dc)) = (ability, dc.and_then(Value::as_i64)) else {
        return Value::Null;
    };
    let ruling = "As the spell's text says";
    json!({
        "save": {
            "ability": ability,
            "dc": { "fixed": dc },
            "onFail": { "damage": "none", "ruling": ruling },
            "onSuccess": { "damage": "none", "ruling": ruling },
        }
    })
}

/// Spec 122 FR-012: a spell's printed save DC and attack bonus are the
/// caster's. A spell with no attack row of its own keeps them on its link.
fn spell_saves(plan: &mut ImportPlan) {
    for change in plan
        .content
        .iter_mut()
        .filter(|c| c.kind == "spell" && !c.removed && c.link.attack.is_none())
    {
        let save_dc = change.fields.get("save_dc").filter(|v| v.is_number());
        let to_hit = change.fields.get("attack_bonus").filter(|v| v.is_number());
        if save_dc.is_none() && to_hit.is_none() {
            continue;
        }
        let save_ability = change
            .fields
            .get("save_ability")
            .and_then(Value::as_str)
            .and_then(ability_name);
        change.link.attack = Some(json!({
            "to_hit": to_hit,
            "save_dc": save_dc,
            "save_ability": save_ability,
            "rules": save_rules(save_ability, save_dc),
            "effects": [],
        }));
    }
}

/// The kinds whose text D&D Beyond prints with the character's computed
/// numbers in it ("your AC equals 17"): features, feats, species traits,
/// and an attack staged as a feature of its own.
fn is_feature_like(kind: &str) -> bool {
    matches!(kind, "feature" | "feat" | "species_trait" | "attack")
}

fn has_digit(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit())
}

/// Each run of digits as `#`: "AC equals 17" and "AC equals 16" are one rule.
fn mask_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_number = false;
    for c in text.chars() {
        if c.is_ascii_digit() {
            if !in_number {
                out.push('#');
            }
            in_number = true;
        } else {
            in_number = false;
            out.push(c);
        }
    }
    out
}

/// Spec 122 FR-021: a feature's text with the character's numbers in it,
/// or with what its choices say, is the character's: the whole of it, as
/// the sheet prints it, rides on the link.
fn character_text(plan: &mut ImportPlan) {
    for change in plan
        .content
        .iter_mut()
        .filter(|c| is_feature_like(&c.kind) && !c.removed)
    {
        let description = change
            .fields
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let numbered = has_digit(&description);
        let choices = change.link.details.take();
        change.link.details = match (numbered, choices) {
            (_, Some(choices)) if !description.is_empty() => {
                Some(format!("{description}\n\n{choices}"))
            }
            (_, Some(choices)) => Some(choices),
            (true, None) => Some(description),
            (false, None) => None,
        };
    }
}

/// Spec 122 FR-011, FR-012, FR-020: what a piece is compared by, leaving out
/// what is the character's: an attack's numbers, a spell's save DC and
/// attack bonus, and the numbers in a feature's text.
fn identities(plan: &mut ImportPlan) {
    for change in plan.content.iter_mut().filter(|c| !c.removed) {
        let Some(fields) = change.fields.as_object() else {
            continue;
        };
        let mut identity = fields.clone();
        let mut differs = false;
        if let Some(attack) = identity.get_mut("attack").and_then(Value::as_object_mut) {
            for key in ["to_hit", "damage", "effects", "save_dc"] {
                differs |= attack.remove(key).is_some();
            }
        }
        let own: &[&str] = match change.kind.as_str() {
            "spell" => &["save_dc", "attack_bonus"],
            "attack" => &["to_hit", "damage", "hit", "save_dc"],
            _ => &[],
        };
        for key in own {
            differs |= identity.remove(*key).is_some();
        }
        if is_feature_like(&change.kind) {
            if let Some(Value::String(text)) = identity.get_mut("description") {
                if has_digit(text) {
                    *text = mask_numbers(text);
                    differs = true;
                }
            }
        }
        if differs {
            change.identity = Some(Value::Object(identity));
        }
    }
}

/// Uses of Rage by Barbarian level (2024 rules; 2014 differs only at 20).
fn rage_uses(level: i32) -> Option<i32> {
    Some(match level {
        1..=2 => 2,
        3..=5 => 3,
        6..=11 => 4,
        12..=16 => 5,
        17..=20 => 6,
        _ => return None,
    })
}

/// Spec 122 FR-050 (research R8): D&D Beyond's export prints no uses for
/// Rage anywhere. With none on the sheet, the Barbarian table's number for
/// the character's level, said to be the rules' and not the sheet's.
fn rage(reading: &ImportedCharacter, plan: &mut ImportPlan) {
    let level = reading
        .classes
        .iter()
        .find(|c| c.name.value.as_deref() == Some("Barbarian"))
        .and_then(|c| c.level.value);
    let Some((level, uses)) = level.and_then(|l| Some((l, rage_uses(l)?))) else {
        return;
    };
    for change in plan.content.iter_mut().filter(|c| {
        c.kind == "feature"
            && c.normalised == "rage"
            && !c.removed
            && c.link.uses.is_none()
            && c.link.granted_by.iter().any(|g| g == "Barbarian")
    }) {
        change.link.uses = Some(uses);
        change.link.recharge = Some("long_rest".to_string());
        change.certainty = PlanCertainty::Uncertain;
        change.reason = Some(format!(
            "The sheet prints no uses for Rage; {uses} is the Barbarian table's number at level {level}."
        ));
    }
}

/// "Range (80/320)" in a row's notes.
fn parenthesised_range(notes: &str, word: &str) -> Option<(i64, i64)> {
    let after = notes.split(&format!("{word} (")).nth(1)?;
    let (inside, _) = after.split_once(')')?;
    let (normal, long) = inside.split_once('/')?;
    Some((normal.trim().parse().ok()?, long.trim().parse().ok()?))
}

/// A spell's "120 ft.".
fn feet(range: &str) -> Option<i64> {
    range.strip_suffix(" ft.")?.trim().parse().ok()
}

/// What the sheet printed that the rules derive. A modifier is checked
/// against its score, the proficiency bonus against the level, and
/// Perception against Wisdom and its mark, which is what the table rolls
/// most. Other skills, saves and passives are not, because a feat or an item
/// moves them and the rules here would cry wolf.
fn cross_checks(reading: &ImportedCharacter, plan: &mut ImportPlan) {
    for (short, _) in ABILITIES {
        let printed = reading
            .derived
            .get(&format!("modifier.{short}"))
            .and_then(|f| f.value);
        let score = reading.abilities.get(short).and_then(|f| f.value);
        if let (Some(printed), Some(score)) = (printed, score) {
            let base = format!("abilities.{short}");
            plan.cross_check(
                &format!("derived.modifier.{short}"),
                json!(printed),
                json!(crate::rules::ability_modifier(score)),
                &[base.as_str()],
            );
        }
    }
    let levels: Option<Vec<i32>> = reading.classes.iter().map(|c| c.level.value).collect();
    let level = levels
        .filter(|levels| !levels.is_empty())
        .map(|levels| levels.iter().sum::<i32>());
    let printed = reading
        .derived
        .get("proficiency_bonus")
        .and_then(|f| f.value);
    let bonus = level.and_then(crate::rules::proficiency_bonus);
    if let (Some(printed), Some(bonus)) = (printed, bonus) {
        plan.cross_check(
            "derived.proficiency_bonus",
            json!(printed),
            json!(bonus),
            &["classes"],
        );
    }
    if let Some(bonus) = bonus {
        perception(reading, bonus, plan);
    }
}

/// Wisdom's modifier plus the bonus the mark gives: half of it rounded down
/// for Jack of All Trades, double for expertise.
fn perception(reading: &ImportedCharacter, bonus: i32, plan: &mut ImportPlan) {
    let printed = reading
        .derived
        .get("skill.perception")
        .and_then(|f| f.value);
    let wis = reading.abilities.get("wis").and_then(|f| f.value);
    let mark = reading
        .proficiencies
        .skills
        .get("perception")
        .and_then(|f| f.value);
    let (Some(printed), Some(wis), Some(mark)) = (printed, wis, mark) else {
        return;
    };
    let from_mark = match mark {
        SkillMark::None => 0,
        SkillMark::Half => bonus / 2,
        SkillMark::Proficient => bonus,
        SkillMark::Expertise => bonus * 2,
    };
    plan.cross_check(
        "derived.skill.perception",
        json!(printed),
        json!(crate::rules::ability_modifier(wis) + from_mark),
        &["proficiencies.skills"],
    );
}

#[cfg(test)]
#[path = "sheet_import_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sheet_import_party_tests.rs"]
mod party_tests;
