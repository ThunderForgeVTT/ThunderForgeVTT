//! Spec 117: the pure text work behind the assistant lore tools. Exact
//! replacements (US3), unified diffs and the links an edit adds (US7, US8),
//! and sections by heading (US9). No database, no GraphQL: each is tested
//! on strings alone (`lore_assistant_text_tests`).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

/// Why a set of replacements was refused. Positions are 1-based, as an
/// assistant counts the list it sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceError {
    /// No replacements at all.
    Nothing,
    /// An empty `oldText`, which would match everywhere.
    Empty(usize),
    /// An `oldText` not in the text (as it stood when its turn came).
    NotFound(usize),
    /// An `oldText` found more than once: (position, times).
    Ambiguous(usize, usize),
}

impl ReplaceError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Nothing | Self::Empty(_) => "LORE_EDIT_EMPTY",
            Self::NotFound(_) => "LORE_EDIT_NOT_FOUND",
            Self::Ambiguous(..) => "LORE_EDIT_AMBIGUOUS",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Nothing => "Send at least one replacement.".to_owned(),
            Self::Empty(n) => {
                format!("Replacement {n} has an empty oldText; quote the text to change.")
            }
            Self::NotFound(n) => format!(
                "Replacement {n}'s oldText is not in the entry (as it stands after the replacements before it). Read the entry again and quote it exactly."
            ),
            Self::Ambiguous(n, times) => format!(
                "Replacement {n}'s oldText occurs {times} times; quote more of the text around it so it occurs once."
            ),
        }
    }
}

/// Applies `replacements` in order, each to the text the one before left.
/// Each `old` must be non-empty and occur exactly once at its turn.
pub fn apply_replacements(
    text: &str,
    replacements: &[(String, String)],
) -> Result<String, ReplaceError> {
    if replacements.is_empty() {
        return Err(ReplaceError::Nothing);
    }
    let mut out = text.to_owned();
    for (i, (old, new)) in replacements.iter().enumerate() {
        let n = i + 1;
        if old.is_empty() {
            return Err(ReplaceError::Empty(n));
        }
        let times = out.matches(old.as_str()).count();
        match times {
            0 => return Err(ReplaceError::NotFound(n)),
            1 => out = out.replacen(old.as_str(), new, 1),
            _ => return Err(ReplaceError::Ambiguous(n, times)),
        }
    }
    Ok(out)
}

/// A unified diff of two Markdown texts, three lines of context, with the
/// two sides named in its header. Empty when they are the same.
pub fn unified_diff(old: &str, new: &str, old_name: &str, new_name: &str) -> String {
    if old == new {
        return String::new();
    }
    similar::TextDiff::from_lines(old, new)
        .unified_diff()
        .context_radius(3)
        .header(old_name, new_name)
        .to_string()
}

static WIKI_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]").expect("wiki link pattern"));

/// The `[[link]]` targets in `text`, trimmed, each once.
pub fn link_targets(text: &str) -> BTreeSet<String> {
    WIKI_LINK
        .captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_owned()))
        .filter(|t| !t.is_empty())
        .collect()
}

/// The link targets `new` has and `old` had not (case ignored), in order.
pub fn added_links(old: &str, new: &str) -> Vec<String> {
    let before: BTreeSet<String> = link_targets(old).iter().map(|t| t.to_lowercase()).collect();
    link_targets(new)
        .into_iter()
        .filter(|t| !before.contains(&t.to_lowercase()))
        .collect()
}

/// A heading of an entry: its text, level and anchor on the rendered page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub text: String,
    pub level: i32,
    /// `h-` and comrak's anchor, made unique as the renderer makes it.
    pub anchor: String,
    /// 1-based line its source starts on.
    line: usize,
}

impl From<Heading> for crate::graphql::lore_assistant::LoreHeading {
    fn from(h: Heading) -> Self {
        Self {
            text: h.text,
            level: h.level,
            anchor: h.anchor,
        }
    }
}

/// Spec 127 (T045): parsed through the renderer's budgets
/// (`markdown::bounds`). Text over 256 KiB has no headings to offer; a
/// flattened line keeps its line number, so sections still cut the source.
fn parse_headings(markdown: &str) -> Vec<Heading> {
    let Ok(markdown) = crate::markdown::bounds::bound(markdown) else {
        return Vec::new();
    };
    let mut options = comrak::Options::default();
    options.extension.table = true;
    options.extension.tasklist = true;
    options.extension.strikethrough = true;
    options.extension.autolink = true;
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, &markdown, &options);
    let mut anchorizer = comrak::Anchorizer::new();
    let mut out = Vec::new();
    for node in root.descendants() {
        let (level, line) = {
            let data = node.data();
            match &data.value {
                comrak::nodes::NodeValue::Heading(h) => {
                    (i32::from(h.level), data.sourcepos.start.line)
                }
                _ => continue,
            }
        };
        let text = node.collect_text();
        let anchor = format!("h-{}", anchorizer.anchorize(&text));
        out.push(Heading {
            text: text.trim().to_owned(),
            level,
            anchor,
            line,
        });
    }
    out
}

/// Every heading of `markdown`, in order, for the reader to choose from.
pub fn headings(markdown: &str) -> Vec<crate::graphql::lore_assistant::LoreHeading> {
    parse_headings(markdown)
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Which section is asked for.
#[derive(Debug, Clone)]
pub enum Wanted {
    Text(String),
    Anchor(String),
}

/// A section found: its heading and its Markdown, heading line included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub heading: crate::graphql::lore_assistant::LoreHeading,
    pub markdown: String,
}

/// The section `wanted` names: from its heading to the line before the
/// next heading of the same or a higher level (sub-sections included).
/// `Ok(None)` when there is none; `Err(anchors)` when a heading's text
/// names several.
pub fn section(markdown: &str, wanted: &Wanted) -> Result<Option<Section>, Vec<String>> {
    let all = parse_headings(markdown);
    let matching: Vec<usize> = all
        .iter()
        .enumerate()
        .filter(|(_, h)| match wanted {
            Wanted::Text(t) => h.text.to_lowercase() == t.trim().to_lowercase(),
            Wanted::Anchor(a) => {
                let a = a.trim().trim_start_matches('#');
                h.anchor == a || h.anchor.strip_prefix("h-") == Some(a)
            }
        })
        .map(|(i, _)| i)
        .collect();
    let index = match matching.as_slice() {
        [] => return Ok(None),
        [one] => *one,
        many => return Err(many.iter().map(|i| all[*i].anchor.clone()).collect()),
    };
    let start = all[index].line;
    let end = all[index + 1..]
        .iter()
        .find(|h| h.level <= all[index].level)
        .map(|h| h.line);
    let lines: Vec<&str> = markdown.split_inclusive('\n').collect();
    let last = end
        .map_or(lines.len(), |e| e.saturating_sub(1))
        .min(lines.len());
    let first = start.saturating_sub(1).min(last);
    Ok(Some(Section {
        heading: all[index].clone().into(),
        markdown: lines[first..last].concat(),
    }))
}

#[cfg(test)]
#[path = "lore_assistant_text_tests.rs"]
mod tests;
