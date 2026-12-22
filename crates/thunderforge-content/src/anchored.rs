//! Reading a block of labelled fields (spec 049 FR-001a).
//!
//! An anchored kind is one whose entries begin with a label that appears
//! nowhere else — armour class, for a 5e creature. Find the label, walk to the
//! name, read the declared fields between there and the next one.
//!
//! # Why an anchor rather than a heading
//!
//! Headings were tried first, in effect, and the corpus says no: a real book's
//! creature name, its size-and-type line and its armour class are not reliably
//! adjacent, running heads and page numbers land between them, and plenty of
//! headings are not entries at all. An unambiguous label is the one thing a
//! book is consistent about, and it is why 2155 creatures read out of 246
//! books while the same code finds nothing at all when pointed at prose.
//!
//! This names no game system, and must not: `scripts/check-system-registry.mjs`
//! fails the build for it. Every label it looks for arrives from the pack.

use thunderforge_canvas_core::content_patterns::{
    FieldKind, NamePosition, NamePreference, Pattern,
};

use crate::{
    Entry, NameState, ReadValue, SourceLine, after_label, is_mostly_letters, looks_damaged,
    looks_unreadable,
};

/// How far from the anchor a name may be when the pattern does not say.
const DEFAULT_LOOKBACK: u32 = 6;

/// A name is short. Longer than this and it is a sentence that happens to be
/// set large.
const LONGEST_NAME: usize = 60;

/// Every entry of one anchored kind, in the order they appear.
///
/// Lines must be in reading order. An entry runs from its name to the start of
/// the next one, or to the end of the document.
pub fn entries(lines: &[SourceLine], pattern: &Pattern) -> Vec<Entry> {
    let Some(anchor) = pattern.anchor.as_deref().filter(|a| !a.trim().is_empty()) else {
        // A pattern with no anchor cannot find anything. Validation refuses
        // one at install (`thunderforge_pack_system_spec`); this is the belt to that
        // braces, and returning nothing is the only honest answer.
        return Vec::new();
    };

    let anchors: Vec<usize> = (0..lines.len())
        .filter(|index| after_label(&lines[*index].text, anchor).is_some())
        .collect();

    let lookback = pattern.name.within_lines.unwrap_or(DEFAULT_LOOKBACK) as usize;
    let prefer = pattern.name.prefer.unwrap_or(NamePreference::Largest);
    let position = pattern.name.position.unwrap_or(NamePosition::Before);

    let mut out = Vec::new();
    for (position_in_list, at) in anchors.iter().enumerate() {
        // A name may not be searched for past the previous anchor: everything
        // before that belongs to the previous entry. Without this floor a
        // `largest` preference happily reaches back over a whole entry and
        // returns *its* name, which is louder than the one it wanted.
        let floor = position_in_list
            .checked_sub(1)
            .map(|previous| anchors[previous] + 1)
            .unwrap_or(0);
        let next_floor = *at + 1;

        let ends_at = anchors
            .get(position_in_list + 1)
            .map(|next| {
                name_index(lines, *next, lookback, next_floor, prefer, position)
                    .map_or(*next, |(i, _)| first_of_repeats(lines, i, next_floor))
            })
            .unwrap_or(lines.len());
        let (starts_at, named) =
            name_index(lines, *at, lookback, floor, prefer, position).unwrap_or((*at, false));
        // An entry spans at most the page it starts on and the next. Without
        // this the last entry of a kind runs to the end of the book, taking
        // every later chapter as its text.
        let last_page = lines
            .get(starts_at)
            .map_or(u32::MAX, |line| line.page.saturating_add(1));
        let ends_at = (starts_at..ends_at)
            .find(|i| lines[*i].page > last_page)
            .unwrap_or(ends_at);
        if starts_at >= ends_at {
            continue;
        }
        if let Some(entry) = read_one(&lines[starts_at..ends_at], named, pattern) {
            out.push(entry);
        }
    }
    out
}

/// A book that prints a name twice (a shadow layer under the heading) gives
/// identical lines in a row; the next entry starts at the first of them, so
/// the entry before never ends with that name.
fn first_of_repeats(lines: &[SourceLine], mut at: usize, floor: usize) -> usize {
    while at > floor && lines[at - 1].text.trim() == lines[at].text.trim() {
        at -= 1;
    }
    at
}

/// Walk from an anchor to the entry's name.
///
/// Returns the name's index and whether it is really a name. An entry whose
/// name could not be found is still worth keeping when its declared fields
/// read cleanly — so the nearest line stands in and the caller marks it
/// uncertain, rather than throwing the entry away.
fn name_index(
    lines: &[SourceLine],
    anchor: usize,
    lookback: usize,
    floor: usize,
    prefer: NamePreference,
    position: NamePosition,
) -> Option<(usize, bool)> {
    let range: Vec<usize> = match position {
        NamePosition::Before => (anchor.saturating_sub(lookback).max(floor)..anchor)
            .rev()
            .collect(),
        NamePosition::After => ((anchor + 1)..(anchor + 1 + lookback).min(lines.len())).collect(),
    };

    let candidates: Vec<usize> = range
        .into_iter()
        .filter(|index| {
            let line = &lines[*index];
            !line.text.trim().is_empty()
                && line.text.chars().count() <= LONGEST_NAME
                && (line.bold || line.size > lines[anchor].size)
        })
        .collect();

    let chosen = match prefer {
        // Nearest first, because `range` is already ordered away from the
        // anchor.
        NamePreference::Nearest => candidates.first().copied(),
        NamePreference::Bold => candidates
            .iter()
            .copied()
            .find(|index| lines[*index].bold)
            .or_else(|| candidates.first().copied()),
        // Strictly greater, so that equal sizes leave the first candidate —
        // which `range` has already ordered nearest-to-the-anchor — in place.
        NamePreference::Largest => candidates.iter().copied().reduce(|best, next| {
            if lines[next].size > lines[best].size {
                next
            } else {
                best
            }
        }),
    };

    match chosen {
        Some(index) => Some((index, true)),
        // Nothing that looks like a name. Fall back to the nearest non-empty
        // line so the entry still has something to be called.
        None => match position {
            NamePosition::Before => (anchor.saturating_sub(lookback).max(floor)..anchor)
                .rev()
                .find(|index| !lines[*index].text.trim().is_empty())
                .map(|index| (index, false)),
            NamePosition::After => None,
        },
    }
}

fn read_one(block: &[SourceLine], named: bool, pattern: &Pattern) -> Option<Entry> {
    let first = block.first()?;
    let name = first.text.trim().to_string();
    if name.is_empty() || looks_unreadable(&name) || !is_mostly_letters(&name) {
        return None;
    }

    // Every declared field appears, whether or not it was found. A caller
    // reading this map can tell "looked for and absent" from "never asked
    // about", which is what FR-003's three states are for.
    let mut values = std::collections::BTreeMap::new();
    for field in &pattern.fields {
        values.insert(field.key.clone(), ReadValue::Unread);
    }

    let opens_field = |text: &str| {
        pattern
            .fields
            .iter()
            .any(|field| after_label(text, &field.label).is_some())
    };
    let free = |at: usize, taken: &std::collections::BTreeSet<usize>| {
        let text = block[at].text.trim();
        !text.is_empty() && !opens_field(text) && !taken.contains(&at)
    };

    // Lines a field's value was read from, so the entry's text leaves them
    // out. A label's own line is always left out, read or not.
    let mut taken = std::collections::BTreeSet::new();
    for (at, line) in block.iter().enumerate() {
        let text = line.text.trim();
        for field in &pattern.fields {
            if !values
                .get(&field.key)
                .is_some_and(crate::ReadValue::is_unread)
            {
                continue;
            }
            let Some(rest) = after_label(text, &field.label) else {
                continue;
            };
            let mut next = at + 1;
            let mut value = if rest.is_empty() {
                // A label set alone takes its value from the next two lines:
                // the first that starts with a number or is a short value
                // (SRD 5.2.1 sets AC, HP, CR and some traits so). A sentence
                // never does: a heading followed by prose reads nothing,
                // which keeps a rules chapter that names a label from passing
                // for an entry. A label ending in a colon is waiting for its
                // value, so it takes the next line whatever it says.
                let waiting = text.ends_with(':');
                let chosen = (at + 1..block.len().min(at + 3))
                    .filter(|i| free(*i, &taken))
                    .find(|i| {
                        let next = block[*i].text.trim();
                        waiting
                            || leading_number(next).is_some()
                            || (field.value_kind == FieldKind::Text && is_short_value(next))
                    });
                let Some(chosen) = chosen else {
                    continue;
                };
                taken.insert(chosen);
                next = chosen + 1;
                block[chosen].text.trim().to_string()
            } else {
                rest.to_string()
            };
            // A list that ends in a comma carries on to the next line (SRD
            // 5.2.1 sets a long Immunities line over two).
            while value.ends_with(',') && next < block.len() && free(next, &taken) {
                value.push(' ');
                value.push_str(block[next].text.trim());
                taken.insert(next);
                next += 1;
            }
            values.insert(field.key.clone(), read_as(&value, field.value_kind));
        }
    }

    // Spec 126 FR-035: what is not a field is the entry's text, kept so its
    // rules can be read at review.
    let kept: Vec<&str> = (1..block.len())
        .filter(|at| free(*at, &taken))
        .map(|at| block[at].text.trim())
        .collect();

    // An entry that matched the anchor but read none of its declared fields is
    // a false positive — the anchor's label appearing in ordinary prose.
    if values.values().all(crate::ReadValue::is_unread) {
        return None;
    }

    Some(Entry {
        kind: pattern.kind.clone(),
        name: name.clone(),
        // Uncertain covers both ways a name can be wrong: damaged text, and a
        // name that was never found at all, in which case a neighbouring line
        // is standing in for it.
        name_state: if named && !looks_damaged(&name) {
            NameState::Clear
        } else {
            NameState::Uncertain
        },
        page: first.page,
        values,
        text: (!kept.is_empty()).then(|| join_lines(&kept)),
        suspect: block.iter().any(|line| line.suspect),
        // Filled by the system pack's refinement, if it has one (FR-016).
        extras: None,
    })
}

/// A line short enough to be a value set apart from its label (`Fire`,
/// `Cold, Poison; Exhaustion`) rather than a sentence: at most eight words,
/// not ending a sentence.
fn is_short_value(text: &str) -> bool {
    !text.is_empty() && text.split_whitespace().count() <= 8 && !text.ends_with('.')
}

/// Lines joined into running text, with a word broken over two lines made
/// whole again. A syllable break reads as a hyphen set apart from its word
/// (`Dexter -`) and loses it; a compound's break keeps its hyphen against
/// the word (`40-foot-`) and joins with no space.
fn join_lines(lines: &[&str]) -> String {
    let mut out = String::new();
    for line in lines {
        if let Some(stem) = out
            .strip_suffix(" -")
            .filter(|s| s.ends_with(char::is_alphabetic))
        {
            out.truncate(stem.len());
        } else if out.ends_with('-') && out[..out.len() - 1].ends_with(char::is_alphabetic) {
            // A compound broken at its hyphen: keep it, no space.
        } else if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// Read one value as the kind its system declared it to be.
///
/// A value that will not parse is **uncertain with the text exactly as read**,
/// never coerced and never dropped. `Speed 30 ft., fly 60 ft.` is not an
/// integer and is also exactly what the book says; turning it into `30` would
/// be inventing, and dropping it would be losing.
fn read_as(text: &str, kind: FieldKind) -> ReadValue {
    if looks_damaged(text) {
        return ReadValue::Uncertain(text.to_string());
    }
    let parses = match kind {
        FieldKind::Text => true,
        FieldKind::Integer => leading_number(text).is_some_and(|n| n.fract() == 0.0),
        FieldKind::Number => leading_number(text).is_some(),
    };
    if parses {
        ReadValue::Clear(text.to_string())
    } else {
        ReadValue::Uncertain(text.to_string())
    }
}

/// The number a value starts with, if it starts with one.
///
/// Leading rather than whole-string, because a declared integer in a real book
/// is `17 (natural armor)` far more often than it is `17`.
fn leading_number(text: &str) -> Option<f64> {
    let digits: String = text
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    digits.parse::<f64>().ok()
}
