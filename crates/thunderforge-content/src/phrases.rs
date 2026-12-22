//! Reading saves and traits from rule text by declared phrases (spec 126
//! R17).
//!
//! A pack declares `rulesPhrases`: literal words with typed slots, each one
//! matched against one whole sentence, and the `RulesBlock` fragment the
//! sentence yields. Nothing here knows a word of any game's language: every
//! word it recognises is a template's literal or a value from the same
//! manifest's vocabularies (save abilities, conditions, damage types).
//!
//! A sentence matches a template whole or not at all, so nothing is guessed
//! (FR-031). A sentence no phrase matches becomes an unexpressed part. A
//! phrase may yield `{"missingKind": …}` instead of a fragment: the sentence
//! is recognised as something the engine does not run, and the part says
//! what kind of thing it is.
//!
//! `{area}` is the one slot that takes any words: the place or the creatures
//! a sentence speaks of, which the person running the table resolves by
//! choosing targets. It is captured, never interpreted.

use serde_json::{Map, Value, json};
use thunderforge_rules::manifest::{PhraseKind, RulesPhrase};

/// `text` split into sentences: at a full stop followed by a space and a
/// capital letter, or at the end. Abbreviations ending in a full stop before
/// a lower-case word ("10 ft. away") stay inside their sentence.
pub fn sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '.'
            && i + 2 < chars.len()
            && chars[i + 1] == ' '
            && (chars[i + 2].is_uppercase() || chars[i + 2] == '“' || chars[i + 2] == '"')
        {
            let s: String = chars[start..=i].iter().collect();
            if !s.trim().is_empty() {
                out.push(s.trim().to_string());
            }
            start = i + 2;
            i += 2;
            continue;
        }
        i += 1;
    }
    let tail: String = chars[start.min(chars.len())..].iter().collect();
    if !tail.trim().is_empty() {
        out.push(tail.trim().to_string());
    }
    out
}

/// Lower case, one space, straight apostrophes, no closing full stop.
fn normalise(text: &str) -> String {
    let lowered = text
        .replace(['’', '‘'], "'")
        .replace(['“', '”'], "\"")
        .to_lowercase();
    let collapsed = lowered.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim_end_matches('.').trim().to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Literal(String),
    Slot(String),
}

/// A literal as a sentence is normalised, keeping the spaces at its edges.
fn literal(text: &str) -> String {
    let lowered = text
        .replace(['’', '‘'], "'")
        .replace(['“', '”'], "\"")
        .to_lowercase();
    let mut out = String::new();
    let mut space = false;
    for c in lowered.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

fn pieces(template: &str) -> Vec<Piece> {
    let template = template.trim().trim_end_matches('.');
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        if open > 0 {
            out.push(Piece::Literal(literal(&rest[..open])));
        }
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push(Piece::Literal(literal(&rest[open..])));
            return out;
        };
        out.push(Piece::Slot(after[..close].to_string()));
        rest = &after[close + 1..];
    }
    if !rest.is_empty() {
        out.push(Piece::Literal(literal(rest)));
    }
    out
}

/// One vocabulary: (what a sentence says, lower case) → id.
type Vocabulary = Vec<(String, String)>;

struct Vocabularies {
    abilities: Vocabulary,
    conditions: Vocabulary,
    damage_types: Vocabulary,
}

fn listed(manifest: &Value, key: &str) -> Vocabulary {
    let mut out = Vec::new();
    for item in manifest
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        out.push((id.to_lowercase(), id.to_string()));
        if let Some(label) = item.get("label").and_then(Value::as_str) {
            out.push((label.to_lowercase(), id.to_string()));
        }
    }
    // Longest first, so "lightly obscured" wins over "lightly".
    out.sort_by_key(|entry| std::cmp::Reverse(entry.0.len()));
    out
}

impl Vocabularies {
    fn of(manifest: &Value) -> Self {
        let mut abilities: Vocabulary = manifest
            .pointer("/combat/saves/checks")
            .and_then(Value::as_object)
            .map(|checks| {
                checks
                    .keys()
                    .map(|k| (k.to_lowercase(), k.clone()))
                    .collect()
            })
            .unwrap_or_default();
        abilities.sort_by_key(|entry| std::cmp::Reverse(entry.0.len()));
        Self {
            abilities,
            conditions: listed(manifest, "conditions"),
            damage_types: listed(manifest, "damageTypes"),
        }
    }
}

fn at_word_end(s: &str, at: usize) -> bool {
    s[at..].chars().next().is_none_or(|c| !c.is_alphanumeric())
}

/// A slot's possible values at the start of `s`: (bytes consumed, value).
fn candidates(slot: &str, s: &str, vocab: &Vocabularies) -> Vec<(usize, Value)> {
    let from = |v: &Vocabulary| -> Vec<(usize, Value)> {
        v.iter()
            .filter(|(word, _)| s.starts_with(word.as_str()) && at_word_end(s, word.len()))
            .map(|(word, id)| (word.len(), Value::String(id.clone())))
            .collect()
    };
    match slot {
        "ability" => from(&vocab.abilities),
        "condition" => from(&vocab.conditions),
        "damageType" => from(&vocab.damage_types),
        "damageTypes" => damage_list(s, vocab),
        "dc" | "n" => {
            let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
            match digits.parse::<i64>() {
                Ok(n) if at_word_end(s, digits.len()) => vec![(digits.len(), json!(n))],
                _ => Vec::new(),
            }
        }
        "dice" => dice(s).into_iter().collect(),
        // Any words: every possible end, shortest first.
        "area" => s
            .char_indices()
            .map(|(i, c)| i + c.len_utf8())
            .filter(|&end| at_word_end(s, end))
            .map(|end| (end, Value::String(s[..end].to_string())))
            .collect(),
        _ => Vec::new(),
    }
}

/// `8d6`, `d20`, `7d8 + 30`.
fn dice(s: &str) -> Option<(usize, Value)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'd' {
        return None;
    }
    i += 1;
    let faces = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == faces {
        return None;
    }
    let mut end = i;
    let rest = &s[i..];
    for sign in [" + ", " - "] {
        if let Some(after) = rest.strip_prefix(sign) {
            let digits = after.chars().take_while(char::is_ascii_digit).count();
            if digits > 0 {
                end = i + sign.len() + digits;
            }
        }
    }
    at_word_end(s, end).then(|| (end, Value::String(s[..end].to_string())))
}

/// A list of damage types: "fire", "fire and cold", "fire, cold, and acid".
fn damage_list(s: &str, vocab: &Vocabularies) -> Vec<(usize, Value)> {
    let mut out = Vec::new();
    let mut ids = Vec::new();
    let mut at = 0;
    while let Some((len, Value::String(id))) =
        candidates("damageType", &s[at..], vocab).into_iter().next()
    {
        at += len;
        ids.push(Value::String(id));
        out.push((at, Value::Array(ids.clone())));
        let rest = &s[at..];
        let sep = [", and ", ", or ", ", ", " and ", " or "]
            .into_iter()
            .find(|sep| rest.starts_with(sep));
        match sep {
            Some(sep) => at += sep.len(),
            None => break,
        }
    }
    out
}

type Captures = Vec<(String, Value)>;

fn matches(pieces: &[Piece], s: &str, vocab: &Vocabularies, caps: &mut Captures) -> bool {
    let Some((first, rest)) = pieces.split_first() else {
        return s.is_empty();
    };
    match first {
        Piece::Literal(lit) => {
            s.starts_with(lit.as_str()) && matches(rest, &s[lit.len()..], vocab, caps)
        }
        Piece::Slot(slot) => {
            for (len, value) in candidates(slot, s, vocab) {
                caps.push((slot.clone(), value));
                if matches(rest, &s[len..], vocab, caps) {
                    return true;
                }
                caps.pop();
            }
            false
        }
    }
}

/// `yields` with each `"{slot}"` string replaced by what the sentence said.
fn fill(yields: &Value, caps: &Captures) -> Value {
    match yields {
        Value::String(s) if s.starts_with('{') && s.ends_with('}') => {
            let slot = &s[1..s.len() - 1];
            caps.iter()
                .find(|(name, _)| name == slot)
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Null)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| fill(v, caps)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), fill(v, caps)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Objects merge key by key, arrays gather without repeats, anything else
/// is the later sentence's.
fn merge(into: &mut Value, from: Value) {
    match (into, from) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k).or_insert(Value::Null), v);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for v in b {
                if !a.contains(&v) {
                    a.push(v);
                }
            }
        }
        (slot, v) => *slot = v,
    }
}

/// What a matched sentence is expressed by: the most specific piece its
/// fragment carries.
fn expressed_by(fragment: &Value) -> Option<String> {
    let condition = fragment
        .pointer("/save/onFail/conditions/0")
        .and_then(Value::as_str);
    if let Some(id) = condition {
        return Some(format!("condition:{id}"));
    }
    ["concentration", "repeat", "save", "duration", "critical"]
        .into_iter()
        .find(|key| fragment.get(*key).is_some())
        .map(str::to_string)
}

fn phrases_of(manifest: &Value, kind: PhraseKind) -> Vec<(Vec<Piece>, Value)> {
    manifest
        .get("rulesPhrases")
        .cloned()
        .and_then(|raw| serde_json::from_value::<Vec<RulesPhrase>>(raw).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.kind == kind)
        .map(|p| (pieces(&p.template), p.yields))
        .collect()
}

/// An entry's text read into a `RulesBlock` (as JSON) with one part per
/// sentence; `None` when there is no text. `texts` are read in order: a
/// field (a spell's duration) and then its description, say.
pub fn read_rules(kind: PhraseKind, texts: &[&str], manifest: &Value) -> Option<Value> {
    let vocab = Vocabularies::of(manifest);
    let phrases = phrases_of(manifest, kind);
    let mut block = Value::Object(Map::new());
    let mut parts = Vec::new();
    for text in texts {
        for sentence in sentences(text) {
            let norm = normalise(&sentence);
            let mut part = Map::new();
            part.insert("text".into(), Value::String(sentence.clone()));
            let hit = phrases.iter().find_map(|(pieces, yields)| {
                let mut caps = Vec::new();
                matches(pieces, &norm, &vocab, &mut caps).then(|| fill(yields, &caps))
            });
            match hit {
                Some(fragment) => match fragment.get("missingKind").cloned() {
                    Some(missing) => {
                        part.insert("missingKind".into(), missing);
                    }
                    None => {
                        match expressed_by(&fragment) {
                            Some(by) => {
                                part.insert("expressedBy".into(), Value::String(by));
                            }
                            None => {
                                part.insert("missingKind".into(), json!("other"));
                            }
                        }
                        merge(&mut block, fragment);
                    }
                },
                None => {
                    part.insert("missingKind".into(), json!("other"));
                }
            }
            parts.push(Value::Object(part));
        }
    }
    if parts.is_empty() {
        return None;
    }
    complete_save(&mut block);
    block["parts"] = Value::Array(parts);
    Some(block)
}

/// An imported entry's rules (spec 126 T063, FR-035), read the way
/// [`read_rules`] reads any text, with the entry's kind as the phrase kind.
///
/// A kind no phrase kind names carries none, and so does an entry with
/// nothing to read. A labelled field joins the reading only when a phrase
/// reads it (a duration with concentration in it): the rest are labels, not
/// rule text, and counting them as unread rules would lower every entry for
/// its casting time. What is read is kept only when it validates against the
/// same manifest; the server reads it again on arrival rather than trusting
/// a payload.
pub fn rules_of_entry(entry: &crate::Entry, manifest: &Value) -> Option<Value> {
    let kind: PhraseKind = serde_json::from_value(Value::String(entry.kind.clone())).ok()?;
    let mut texts: Vec<&str> = entry
        .values
        .values()
        .filter_map(crate::ReadValue::text)
        .filter(|field| {
            read_rules(kind, &[field], manifest)
                .and_then(|block| block.get("parts").cloned())
                .and_then(|parts| parts.as_array().cloned())
                .is_some_and(|parts| parts.iter().any(|p| p.get("expressedBy").is_some()))
        })
        .collect();
    if let Some(text) = entry.text.as_deref().filter(|t| !t.trim().is_empty()) {
        texts.push(text);
    }
    let trait_parts = trait_parts(entry, manifest);
    let mut read = match read_rules(kind, &texts, manifest) {
        Some(read) => read,
        None if !trait_parts.is_empty() => json!({ "parts": [] }),
        None => return None,
    };
    if let Some(parts) = read.get_mut("parts").and_then(Value::as_array_mut) {
        parts.extend(trait_parts);
    } else if let Some(obj) = read.as_object_mut() {
        obj.insert("parts".into(), Value::Array(trait_parts));
    }
    let block: thunderforge_rules::block::RulesBlock = serde_json::from_value(read.clone()).ok()?;
    block.validate(manifest).ok()?;
    Some(read)
}

/// An entry's damage-trait fields as parts (spec 126 T085): a field counts
/// when its key is the last step of a path the system's
/// `combat.damageTraits` declares (`trait_data.immunities` → `immunities`).
/// The words its vocabularies hold are expressed by `traits`; each piece of
/// prose they do not is a part left to people, named as printed.
fn trait_parts(entry: &crate::Entry, manifest: &Value) -> Vec<Value> {
    let Some(declared) = manifest
        .pointer("/combat/damageTraits")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    let keys: Vec<&str> = declared
        .values()
        .filter_map(Value::as_str)
        .filter_map(|path| path.rsplit('.').next())
        .collect();
    let mut parts = Vec::new();
    for (key, value) in &entry.values {
        if !keys.contains(&key.as_str()) {
            continue;
        }
        let Some(text) = value.text() else { continue };
        let read = read_traits(text, manifest);
        if !(read.damage_types.is_empty() && read.conditions.is_empty()) {
            parts.push(json!({ "text": format!("{key}: {text}"), "expressedBy": "traits" }));
        }
        for word in read.unknown {
            parts.push(json!({ "text": word, "missingKind": "other" }));
        }
    }
    parts
}

/// An imported entry's status at review (spec 126 T063, FR-035), judged
/// the way the server judges the stored entry: its rules as
/// [`rules_of_entry`] reads them, and whether it has any text or fields.
pub fn status_of_entry(
    entry: &crate::Entry,
    manifest: &Value,
) -> thunderforge_rules::status::RulesStatus {
    let rules = rules_of_entry(entry, manifest).and_then(|read| {
        serde_json::from_value::<thunderforge_rules::block::RulesBlock>(read).ok()
    });
    let has_text =
        entry.text.as_deref().is_some_and(|t| !t.trim().is_empty()) || !entry.values.is_empty();
    thunderforge_rules::status::of(rules.as_ref(), has_text, manifest, None)
}

/// A save read from several sentences may lack what none of them said: the
/// DC comes from the caster, and an outcome no sentence names does nothing.
fn complete_save(block: &mut Value) {
    let Some(save) = block.get_mut("save").and_then(Value::as_object_mut) else {
        return;
    };
    if !save.contains_key("ability") {
        // A save whose ability no sentence named is no save to roll.
        if let Some(obj) = block.as_object_mut() {
            obj.remove("save");
            obj.remove("repeat");
        }
        return;
    }
    save.entry("dc")
        .or_insert_with(|| json!({ "from": "caster" }));
    for side in ["onFail", "onSuccess"] {
        let outcome = save.entry(side).or_insert_with(|| json!({}));
        if let Some(o) = outcome.as_object_mut() {
            o.entry("damage").or_insert_with(|| json!("none"));
        }
    }
}

/// A creature's trait line split by the manifest's vocabularies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traits {
    pub damage_types: Vec<String>,
    pub conditions: Vec<String>,
    /// Words in neither vocabulary, as printed: the creature runs partly.
    pub unknown: Vec<String>,
}

/// `Poison; Exhaustion, Poisoned` → damage types, conditions, and the words
/// neither vocabulary knows.
pub fn read_traits(line: &str, manifest: &Value) -> Traits {
    let vocab = Vocabularies::of(manifest);
    let mut out = Traits::default();
    let cleaned = line.replace(';', ",");
    for raw in cleaned.split(',') {
        let mut word = raw.trim().trim_end_matches('.').trim();
        for lead in ["and ", "or "] {
            if let Some(rest) = word.strip_prefix(lead) {
                word = rest.trim();
            }
        }
        if word.is_empty() {
            continue;
        }
        let lower = word.to_lowercase();
        let find = |v: &Vocabulary| {
            v.iter()
                .find(|(w, _)| *w == lower)
                .map(|(_, id)| id.clone())
        };
        if let Some(id) = find(&vocab.damage_types) {
            if !out.damage_types.contains(&id) {
                out.damage_types.push(id);
            }
        } else if let Some(id) = find(&vocab.conditions) {
            if !out.conditions.contains(&id) {
                out.conditions.push(id);
            }
        } else {
            out.unknown.push(word.to_string());
        }
    }
    out
}
