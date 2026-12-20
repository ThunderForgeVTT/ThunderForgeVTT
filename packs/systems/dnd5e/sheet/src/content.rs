//! The sheet's rows: spells, features and traits, equipment and attacks
//! (spec 048 T031).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use thunderforge_sheet_import::{ContentLink, Field, ImportedCharacter, NamedContent};

use crate::fields::{DAMAGE_TYPES, Entry, Sheet, parse_int};
use crate::text::{
    MAY_BE_CUT, casting_time_words, collapse_spaces, ends_a_sentence, looks_cut,
    ritual_casting_time, split_save_hit, strip_level_prefix,
};

/// "=== CANTRIPS ===" is 0, "=== 3rd LEVEL ===" is 3.
pub fn spell_level(header: &str) -> Option<i32> {
    let upper = header.to_uppercase();
    if upper.contains("CANTRIP") {
        return Some(0);
    }
    if !upper.contains("LEVEL") {
        return None;
    }
    let digits: String = upper
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

pub fn read_content(sheet: &Sheet, c: &ImportedCharacter) -> Vec<NamedContent> {
    let mut out = features(sheet, c);
    out.extend(spells(sheet));
    out.extend(equipment(sheet));
    out.extend(attacks(sheet));
    out
}

fn item(kind: &str, name: Field<String>) -> NamedContent {
    NamedContent {
        kind: kind.into(),
        name,
        fields: BTreeMap::new(),
        link: ContentLink::default(),
    }
}

fn put(fields: &mut BTreeMap<String, Value>, key: &str, text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        fields.insert(key.into(), json!(text));
    }
}

/// "FIGHTER" as "Fighter", "HILL DWARF" as "Hill Dwarf".
fn title(upper: &str) -> String {
    upper
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first
                    .to_uppercase()
                    .chain(chars.flat_map(char::to_lowercase))
                    .collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// The kind a FEATURES & TRAITS heading's entries are, and what grants them.
/// `Err` holds the heading when this reader does not know it.
fn section(heading: &str, c: &ImportedCharacter) -> Result<(&'static str, Vec<String>), String> {
    let upper = heading.trim().to_uppercase();
    let spelled = |prefix: &str, known: Option<&String>| {
        known
            .filter(|k| k.to_uppercase() == prefix)
            .cloned()
            .unwrap_or_else(|| title(prefix))
    };
    if upper == "FEATS" {
        return Ok(("feat", Vec::new()));
    }
    if upper == "BACKGROUND FEATURE" || upper == "BACKGROUND FEATURES" {
        return Ok((
            "feature",
            c.identity.background.value.iter().cloned().collect(),
        ));
    }
    if let Some(prefix) = upper.strip_suffix(" FEATURES") {
        let class = c
            .classes
            .iter()
            .filter_map(|k| k.name.value.as_ref())
            .find(|name| name.to_uppercase() == prefix);
        return Ok(("feature", vec![spelled(prefix, class)]));
    }
    if let Some(prefix) = upper.strip_suffix(" TRAITS") {
        // The export heads it "GOBLIN SPECIES TRAITS": "Species" belongs to
        // the heading, not to the species' name.
        let prefix = prefix.strip_suffix(" SPECIES").unwrap_or(prefix);
        return Ok((
            "species_trait",
            vec![spelled(prefix, c.identity.species.value.as_ref())],
        ));
    }
    Err(heading.trim().to_string())
}

/// "N / Rest": the uses and how they come back, when N is a number.
fn use_count(text: &str) -> Option<(i32, String)> {
    let (uses, recharge) = text.split_once('/')?;
    let uses = uses.trim().parse::<i32>().ok()?;
    Some((uses, recharge.trim().to_lowercase().replace(' ', "_")))
}

/// "1 Action", "2 Bonus Actions", "1 Reaction", "Special": what a use line
/// prints when it says how the feature is used and nothing else.
fn is_activation(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower == "special" {
        return true;
    }
    let mut words = lower.split_whitespace();
    words.next().is_some_and(|n| n.parse::<u32>().is_ok())
        && words.next().is_some_and(|unit| {
            [
                "action",
                "actions",
                "bonus",
                "reaction",
                "reactions",
                "minute",
                "minutes",
                "hour",
                "hours",
            ]
            .contains(&unit)
        })
}

/// A feature's `|` line (spec 119 FR-002, FR-003; research R3):
///
/// - "1 / Short Rest • 1 Bonus Action": uses, recharge, activation;
/// - "Arcane Abeyance : 1 / Short Rest • Special": the same, for the named
///   part of the feature; a name other than the feature's own prefixes the
///   activation;
/// - "Reactive Spell: 1 Reaction": an activation for a named part;
/// - "Chronurgy Magic (EGtW)", "Protector •": what the character chose.
///
/// Anything else is kept whole as the activation.
///
/// Spec 122 (research R9): every choice is kept, joined with "; ". Once a
/// feature has a choice, what follows it describes the choice, which is the
/// character's: an activation then goes to `details`, not the feature's
/// own fields. Uses stay the link's either way.
fn usage(line: &str, entry: &mut NamedContent, details: &mut Vec<String>) {
    let line = line.trim();
    let (label, rest) = match line.split_once(':') {
        Some((label, rest)) if !label.trim().is_empty() && !label.contains('\u{2022}') => {
            (Some(collapse_spaces(label)), rest.trim())
        }
        _ => (None, line),
    };
    let own_name = entry
        .name
        .value
        .as_deref()
        .map(thunderforge_sheet_import::normalise_name);
    let label = label.filter(|l| Some(thunderforge_sheet_import::normalise_name(l)) != own_name);
    let mut parts = rest.split('\u{2022}').map(str::trim);
    let first = parts.next().unwrap_or_default();
    let after: Vec<&str> = parts.filter(|p| !p.is_empty()).collect();

    let chosen = entry.link.choice.is_some();
    let activation = if let Some((uses, recharge)) = use_count(first) {
        entry.link.uses = Some(uses);
        entry.link.recharge = Some(recharge);
        after.join(" \u{2022} ")
    } else if label.is_some() || !after.is_empty() || is_activation(first) {
        // Kept as printed: an activation, or a count that is not a number
        // ("Proficiency Bonus / Long Rest • 1 Action").
        line.to_string()
    } else {
        let choice = collapse_spaces(first);
        if !choice.is_empty() {
            entry.link.choice = Some(match entry.link.choice.take() {
                Some(before) => format!("{before}; {choice}"),
                None => choice,
            });
        }
        return;
    };
    let activation = match label {
        Some(label) if !activation.is_empty() && use_count(first).is_some() => {
            format!("{label}: {activation}")
        }
        _ => activation,
    };
    if activation.trim().is_empty() {
        return;
    }
    if chosen {
        details.push(activation);
    } else {
        put(&mut entry.fields, "activation", &activation);
    }
}

/// Species trait names that say nothing of the species ("Speed"): another
/// species' trait of that name says something else (spec 122 FR-040).
const GENERIC_TRAITS: [&str; 8] = [
    "age",
    "alignment",
    "size",
    "speed",
    "languages",
    "creature type",
    "ability score increase",
    "ability score increases",
];

fn features(sheet: &Sheet, c: &ImportedCharacter) -> Vec<NamedContent> {
    let mut out: Vec<NamedContent> = Vec::new();
    let mut description: Vec<String> = Vec::new();
    // What follows a feature's first choice: the character's (FR-061).
    let mut details: Vec<String> = Vec::new();
    let mut current: Result<(&'static str, Vec<String>), String> = Err(String::new());
    let finish =
        |out: &mut Vec<NamedContent>, description: &mut Vec<String>, details: &mut Vec<String>| {
            if let Some(last) = out.last_mut() {
                if !description.is_empty() {
                    put(&mut last.fields, "description", &description.join("\n"));
                }
                if !details.is_empty() {
                    last.link.details = Some(details.join("\n"));
                }
            }
            description.clear();
            details.clear();
        };
    let columns: Vec<&Entry> = (1..=6)
        .filter_map(|column| sheet.filled(&format!("FeaturesTraits{column}")))
        .collect();
    // Whether the last line read was a feature's text, not a heading, a
    // feature or a use line.
    let mut on_text = false;
    for (index, entry) in columns.iter().enumerate() {
        let entry = *entry;
        let mut lines = entry
            .value
            .lines()
            .map(str::trim)
            .skip_while(|l| l.is_empty())
            .peekable();
        // A sentence the export split across two columns is one paragraph
        // (FR-006): the column before ended mid-sentence, and this one opens
        // on plain text.
        let chosen = out.last().is_some_and(|f| f.link.choice.is_some());
        let text = if chosen {
            &mut details
        } else {
            &mut description
        };
        if on_text
            && let Some(first) = lines.peek()
            && is_plain(first)
            && let Some(last) = text.last_mut()
            && !ends_a_sentence(last)
        {
            last.push(' ');
            last.push_str(first);
            lines.next();
        }
        for trimmed in lines {
            if !trimmed.is_empty() {
                on_text = is_plain(trimmed) && !out.is_empty();
            }
            if let Some(heading) = trimmed
                .strip_prefix("===")
                .and_then(|rest| rest.strip_suffix("==="))
            {
                finish(&mut out, &mut description, &mut details);
                current = section(heading, c);
            } else if let Some(rest) = trimmed.strip_prefix("* ") {
                finish(&mut out, &mut description, &mut details);
                let (name, reference) = match rest.split_once('\u{2022}') {
                    Some((name, reference)) => (name.trim(), reference.trim()),
                    None => (rest.trim(), ""),
                };
                let mut name = collapse_spaces(strip_level_prefix(name));
                if let Ok(("species_trait", by)) = &current
                    && let Some(species) = by.first()
                    && GENERIC_TRAITS.contains(&name.to_lowercase().as_str())
                {
                    name = format!("{species} {name}");
                }
                let name = name.as_str();
                let source = Some(
                    Entry {
                        value: trimmed.to_string(),
                        ..entry.clone()
                    }
                    .source(),
                );
                let (kind, granted_by, field) = match &current {
                    Ok((kind, by)) => (*kind, by.clone(), Field::read(name.to_string(), source)),
                    Err(heading) => (
                        "feature",
                        Vec::new(),
                        Field::uncertain(
                            Some(name.to_string()),
                            if heading.is_empty() {
                                format!(
                                    "{name} is listed under no heading, so what grants it is not known."
                                )
                            } else {
                                format!(
                                    "{name} is listed under \u{201C}{heading}\u{201D}, a heading this reader does not know."
                                )
                            },
                            source,
                        ),
                    ),
                };
                let mut feature = item(kind, field);
                feature.link.granted_by = granted_by;
                put(&mut feature.fields, "source", reference);
                out.push(feature);
            } else if let Some(rest) = trimmed.strip_prefix('|') {
                if let Some(last) = out.last_mut() {
                    usage(rest.trim(), last, &mut details);
                }
            } else if !trimmed.is_empty() && !out.is_empty() {
                if out.last().is_some_and(|f| f.link.choice.is_some()) {
                    details.push(trimmed.to_string());
                } else {
                    description.push(trimmed.to_string());
                }
            }
        }
        // The last column the export filled may have been cut off at its
        // box's end (FR-040): its last feature's text ends mid-sentence.
        if index + 1 == columns.len()
            && on_text
            && let Some(text) = details.last().or(description.last())
            && looks_cut(text)
            && let Some(last) = out.last_mut()
            && last.name.certainty == thunderforge_sheet_import::Certainty::Read
        {
            let value = last.name.value.take();
            let source = last.name.source.take();
            last.name = Field::uncertain(value, MAY_BE_CUT, source);
        }
    }
    finish(&mut out, &mut description, &mut details);
    out
}

/// A line that is neither a heading, a feature, nor a use line.
fn is_plain(line: &str) -> bool {
    !line.is_empty()
        && !line.starts_with("===")
        && !line.starts_with("* ")
        && !line.starts_with('|')
}

/// The spell table, top to bottom: a header row sets the level, and each
/// spell row under it is one spell.
fn spells(sheet: &Sheet) -> Vec<NamedContent> {
    enum Row<'a> {
        Header(&'a Entry),
        Spell(&'a str, &'a Entry),
    }
    let mut rows: Vec<Row> = Vec::new();
    for (name, entry) in sheet.iter() {
        if let Some(n) = name.strip_prefix("spellHeader")
            && !n.is_empty()
            && n.chars().all(|c| c.is_ascii_digit())
        {
            rows.push(Row::Header(entry));
        } else if let Some(n) = name.strip_prefix("spellName")
            && !n.is_empty()
            && n.chars().all(|c| c.is_ascii_digit())
            && !entry.text().is_empty()
        {
            rows.push(Row::Spell(n, entry));
        }
    }
    let top = |row: &Row| match row {
        Row::Header(e) | Row::Spell(_, e) => (e.page, e.rect.y0),
    };
    rows.sort_by(|a, b| {
        let (pa, ya) = top(a);
        let (pb, yb) = top(b);
        pa.cmp(&pb).then(ya.total_cmp(&yb))
    });

    // An export that marks no spell "P" prints "O" in every row, whatever
    // is prepared: there "O" says nothing (FR-012).
    let marks_prepared = rows.iter().any(|row| match row {
        Row::Spell(n, _) => sheet
            .get(&format!("spellPrepared{n}"))
            .is_some_and(|e| e.text() == "P"),
        Row::Header(_) => false,
    });
    let mut out = Vec::new();
    let mut level = None;
    for row in rows {
        match row {
            Row::Header(entry) => level = spell_level(entry.text()),
            Row::Spell(n, entry) => {
                let cell = |column: &str| {
                    sheet
                        .get(&format!("spell{column}{n}"))
                        .map(|e| e.text().to_string())
                        .unwrap_or_default()
                };
                let printed = collapse_spaces(entry.text());
                let (name, ritual) = match printed.strip_suffix("[R]") {
                    Some(name) => (name.trim_end().to_string(), true),
                    None => (printed, false),
                };
                let prepared = cell("Prepared");
                let (prepared, doubt) = match prepared.as_str() {
                    "" => (None, None),
                    "P" => (Some(true), None),
                    "O" if marks_prepared => (Some(false), None),
                    "O" => (None, None),
                    other => (
                        None,
                        Some(format!(
                            "The prepared mark beside {name} is \u{201C}{other}\u{201D}, which this reader does not know."
                        )),
                    ),
                };
                let doubt = doubt.or_else(|| {
                    level
                        .is_none()
                        .then(|| format!("{name} is not under a spell level this reader can read."))
                });
                let field = match doubt {
                    Some(reason) => {
                        Field::uncertain(Some(name.clone()), reason, Some(entry.source()))
                    }
                    None => Field::read(name.clone(), Some(entry.source())),
                };
                let mut spell = item("spell", field);
                if let Some(level) = level {
                    spell.fields.insert("level".into(), json!(level));
                }
                let save_hit = split_save_hit(&cell("SaveHit"));
                if let Some(ability) = save_hit.save_ability {
                    spell.fields.insert("save_ability".into(), json!(ability));
                }
                if let Some(dc) = save_hit.save_dc {
                    spell.fields.insert("save_dc".into(), json!(dc));
                }
                if let Some(bonus) = save_hit.attack_bonus {
                    spell.fields.insert("attack_bonus".into(), json!(bonus));
                }
                // The spell's own casting time; a ritual is `ritual: true`.
                let time = cell("CastingTime");
                let time = if ritual {
                    ritual_casting_time(&time)
                } else {
                    time
                };
                put(
                    &mut spell.fields,
                    "casting_time",
                    &casting_time_words(&time),
                );
                if ritual {
                    spell.fields.insert("ritual".into(), json!(true));
                }
                if cell("Duration")
                    .trim_start()
                    .to_lowercase()
                    .starts_with("concentration")
                {
                    spell.fields.insert("concentration".into(), json!(true));
                }
                for (key, column) in [
                    ("save_hit", "SaveHit"),
                    ("range", "Range"),
                    ("components", "Components"),
                    ("duration", "Duration"),
                    ("source", "Page"),
                    ("notes", "Notes"),
                ] {
                    put(&mut spell.fields, key, &cell(column));
                }
                spell.link.prepared = prepared;
                let by = cell("Source");
                if !by.is_empty() {
                    spell.link.granted_by = vec![by];
                }
                out.push(spell);
            }
        }
    }
    out
}

/// "55 lb." is 55; "--" is no weight.
fn weight(text: &str) -> Option<f64> {
    text.trim()
        .trim_end_matches('.')
        .trim_end_matches("lb")
        .trim_end_matches("lbs")
        .trim()
        .replace(',', "")
        .parse()
        .ok()
}

fn quantity(text: Option<&Entry>) -> Option<i32> {
    text.and_then(|e| parse_int(e.text())).map(|n| n as i32)
}

/// "2 lb.", "0.075 lb.": a weight as the review shows it.
fn pounds(weight: f64) -> String {
    let text = format!("{weight:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} lb.")
}

/// The equipment rows and the attuned items (spec 119 FR-020 to FR-024).
///
/// The export's WEIGHT column is the row's total, so an item's weight is the
/// row's weight over its quantity, to three decimals. Rows of one item are
/// one entry holding their quantities added; rows that disagree on the
/// weight keep the first and say so. An attuned item that is also an
/// equipment row is that entry, attuned.
fn equipment(sheet: &Sheet) -> Vec<NamedContent> {
    let mut out: Vec<NamedContent> = Vec::new();
    // Each entry's per-item weights, in the order the rows gave them.
    let mut weights: Vec<Vec<f64>> = Vec::new();
    let mut add = |name: &Entry, qty: Option<&Entry>, wt: Option<&Entry>, attuned: bool| {
        let printed = collapse_spaces(name.text());
        let key = thunderforge_sheet_import::normalise_name(&printed);
        let quantity = quantity(qty);
        let each = wt
            .and_then(|w| weight(w.text()))
            .map(|total| match quantity {
                Some(n) if n > 0 => (total / f64::from(n) * 1000.0).round() / 1000.0,
                _ => total,
            });
        let held = out.iter().position(|item| {
            item.name
                .value
                .as_deref()
                .is_some_and(|n| thunderforge_sheet_import::normalise_name(n) == key)
        });
        if let Some(index) = held {
            let entry = &mut out[index];
            if attuned {
                entry.link.attuned = Some(true);
                return;
            }
            entry.link.quantity = match (entry.link.quantity, quantity) {
                (Some(a), Some(b)) => Some(a.saturating_add(b)),
                (a, b) => a.or(b),
            };
            if let Some(each) = each {
                weights[index].push(each);
            }
            return;
        }
        let mut entry = item("item", Field::read(printed, Some(name.source())));
        entry.link.quantity = quantity;
        if attuned {
            entry.link.attuned = Some(true);
        }
        out.push(entry);
        weights.push(each.into_iter().collect());
    };
    for row in 0.. {
        let Some(name) = sheet.get(&format!("Eq Name{row}")) else {
            break;
        };
        if !name.text().is_empty() {
            add(
                name,
                sheet.get(&format!("Eq Qty{row}")),
                sheet.get(&format!("Eq Weight{row}")),
                false,
            );
        }
    }
    for row in 1..=3 {
        if let Some(name) = sheet.filled(&format!("Attuned Name{row}")) {
            let wt = sheet
                .get(&format!("Attuned Weight{row}"))
                .or_else(|| sheet.get(&format!("AttunedWeight{row}")));
            add(name, sheet.get(&format!("Attuned Qty{row}")), wt, true);
        }
    }
    for (entry, weights) in out.iter_mut().zip(weights) {
        let Some(first) = weights.first().copied() else {
            continue;
        };
        entry.fields.insert("weight".into(), json!(first));
        if weights.iter().any(|w| (w - first).abs() > f64::EPSILON) {
            let name = entry.name.value.clone().unwrap_or_default();
            let mut seen: Vec<String> = Vec::new();
            for w in &weights {
                let text = pounds(*w);
                if !seen.contains(&text) {
                    seen.push(text);
                }
            }
            let source = entry.name.source.take();
            entry.name = Field::uncertain(
                Some(name.clone()),
                format!(
                    "The sheet lists {name} more than once with different weights ({}); check its weight.",
                    seen.join(", ")
                ),
                source,
            );
        }
    }
    out
}

/// The weapon rows, as the form names them.
const WEAPON_ROWS: [(&str, &str, &str, &str); 6] = [
    ("Wpn Name", "Wpn1 AtkBonus", "Wpn1 Damage", "Wpn Notes 1"),
    ("Wpn Name 2", "Wpn2 AtkBonus", "Wpn2 Damage", "Wpn Notes 2"),
    ("Wpn Name 3", "Wpn3 AtkBonus", "Wpn3 Damage", "Wpn Notes 3"),
    ("Wpn Name 4", "Wpn4 AtkBonus", "Wpn4 Damage", "Wpn Notes 4"),
    ("Wpn Name 5", "Wpn5 AtkBonus", "Wpn5 Damage", "Wpn Notes 5"),
    ("Wpn Name 6", "Wpn6 AtkBonus", "Wpn6 Damage", "Wpn Notes 6"),
];

fn attacks(sheet: &Sheet) -> Vec<NamedContent> {
    let mut out = Vec::new();
    for (name, hit, damage, notes) in WEAPON_ROWS {
        let Some(name) = sheet.filled(name) else {
            continue;
        };
        let mut attack = item(
            "attack",
            Field::read(collapse_spaces(name.text()), Some(name.source())),
        );
        let text = |field: &str| {
            sheet
                .get(field)
                .map(|e| e.text().to_string())
                .unwrap_or_default()
        };
        let hit = text(hit);
        let words: Vec<&str> = hit.split_whitespace().collect();
        match (parse_int(&hit), words.as_slice()) {
            (Some(bonus), _) if hit.starts_with(['+', '-']) => {
                attack.fields.insert("to_hit".into(), json!(bonus));
            }
            (_, [ability, dc]) if dc.parse::<i32>().is_ok() => {
                attack
                    .fields
                    .insert("save_ability".into(), json!(ability.to_lowercase()));
                attack
                    .fields
                    .insert("save_dc".into(), json!(dc.parse::<i32>().unwrap_or(0)));
            }
            _ => put(&mut attack.fields, "hit", &hit),
        }
        let damage = text(damage);
        match damage.rsplit_once(' ') {
            Some((roll, kind)) if DAMAGE_TYPES.contains(&kind.to_lowercase().as_str()) => {
                put(&mut attack.fields, "damage", roll);
                attack
                    .fields
                    .insert("damage_type".into(), json!(kind.to_lowercase()));
            }
            _ => put(&mut attack.fields, "damage", &damage),
        }
        put(&mut attack.fields, "notes", &text(notes));
        out.push(attack);
    }
    out
}
