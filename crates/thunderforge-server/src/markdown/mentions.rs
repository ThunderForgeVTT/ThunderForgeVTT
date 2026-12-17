//! Mentions of a lore entry's names in other text (spec 108 US2, moved here
//! by spec 113): whole words, case ignored, never inside code, a link or a
//! block fence, longest name first.
//!
//! Spec 108's one-entry unlinked mentions, spec 113's linking on save and
//! its whole-world proposals all use these, so "a mention" means one thing.

use uuid::Uuid;

/// How much of the sentence around a mention is shown, each side.
const MENTION_CONTEXT_CHARS: usize = 120;

/// Names shorter than this are never linked automatically (spec 113 FR-003).
pub const MIN_AUTO_LINK_CHARS: usize = 3;

/// Byte ranges of `text` that are not prose a mention may be found in:
/// code (fenced and inline), `[[links]]`, Markdown links and images, and
/// block fences.
fn masked_ranges(text: &str) -> Vec<(usize, usize)> {
    static INLINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"`[^`\n]*`|\[\[[^\]]*\]\]|!?\[[^\]\n]*\]\([^)\n]*\)")
            .expect("masked pattern")
    });
    let mut ranges: Vec<(usize, usize)> = INLINE
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect();
    ranges.extend(fence_ranges(text));
    ranges
}

/// Fenced code blocks and `:::` block fence lines.
fn fence_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut offset = 0;
    let mut fence_start: Option<usize> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        match (fence_start, is_fence) {
            (None, true) => fence_start = Some(offset),
            (Some(start), true) => {
                ranges.push((start, offset + line.len()));
                fence_start = None;
            }
            _ => {}
        }
        if fence_start.is_none() && trimmed.starts_with(":::") {
            ranges.push((offset, offset + line.len()));
        }
        offset += line.len();
    }
    if let Some(start) = fence_start {
        ranges.push((start, text.len()));
    }
    ranges
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Every unlinked mention of any of `names` in `text`, in order, as byte
/// ranges: whole words only, case ignored, never inside code or a link.
pub fn unlinked_mentions(text: &str, names: &[String]) -> Vec<(usize, usize)> {
    let mut names: Vec<&str> = names
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    // Longest first, so "Mother Hesk" wins over "Hesk" at the same place.
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let pattern = format!(
        "(?i){}",
        names
            .iter()
            .map(|n| regex::escape(n))
            .collect::<Vec<_>>()
            .join("|")
    );
    let Ok(found) = regex::Regex::new(&pattern) else {
        return Vec::new();
    };
    let masked = masked_ranges(text);
    found
        .find_iter(text)
        .filter(|m| {
            let before = text[..m.start()].chars().next_back();
            let after = text[m.end()..].chars().next();
            !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
        })
        .filter(|m| !masked.iter().any(|(s, e)| m.start() < *e && m.end() > *s))
        .map(|m| (m.start(), m.end()))
        .collect()
}

/// The sentence around a mention, trimmed to a readable length.
pub fn sentence_around(text: &str, (start, end): (usize, usize)) -> String {
    let stops = ['.', '!', '?', '\n'];
    let from = text[..start]
        .rfind(stops)
        .map(|i| i + 1)
        .unwrap_or(0)
        .max(floor_char(
            text,
            start.saturating_sub(MENTION_CONTEXT_CHARS),
        ));
    let to = text[end..]
        .find(stops)
        .map(|i| end + i + 1)
        .unwrap_or(text.len())
        .min(ceil_char(text, end + MENTION_CONTEXT_CHARS));
    text[from..to]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn floor_char(text: &str, mut i: usize) -> usize {
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_char(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// `text` with its `occurrence`-th unlinked mention made a link, written
/// with the words the author used (any of the names resolves to the
/// entry). `None` when there is no such mention.
pub fn link_mention(text: &str, names: &[String], occurrence: usize) -> Option<String> {
    let (start, end) = *unlinked_mentions(text, names).get(occurrence)?;
    Some(format!(
        "{}[[{}]]{}",
        &text[..start],
        &text[start..end],
        &text[end..]
    ))
}

// ---------------------------------------------------------------------------
// Spec 113: linking on save and across a world.

/// The first unlinked mention of each target in `text`, in text order.
///
/// `targets` pairs each entry with its names (title and aliases). Names
/// shorter than [`MIN_AUTO_LINK_CHARS`], and names two targets share, are
/// ignored, so a name never links to the wrong one of two entries. One scan
/// of the text, whatever the number of targets.
pub fn first_mentions(text: &str, targets: &[(Uuid, Vec<String>)]) -> Vec<(Uuid, (usize, usize))> {
    use std::collections::HashMap;
    let mut owner: HashMap<String, Option<Uuid>> = HashMap::new();
    for (id, names) in targets {
        for name in names {
            let name = name.trim();
            if name.chars().count() < MIN_AUTO_LINK_CHARS {
                continue;
            }
            owner
                .entry(name.to_lowercase())
                .and_modify(|o| {
                    if *o != Some(*id) {
                        *o = None;
                    }
                })
                .or_insert(Some(*id));
        }
    }
    let names: Vec<String> = owner
        .iter()
        .filter(|(_, o)| o.is_some())
        .map(|(n, _)| n.clone())
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for range in unlinked_mentions(text, &names) {
        let words = text[range.0..range.1].to_lowercase();
        let Some(Some(id)) = owner.get(&words) else {
            continue;
        };
        if seen.insert(*id) {
            found.push((*id, range));
        }
    }
    found
}

/// `text` with each range wrapped as `[[...]]`, keeping the author's words.
/// Ranges must not overlap; any order.
pub fn link_ranges(text: &str, ranges: &[(usize, usize)]) -> String {
    let mut sorted: Vec<(usize, usize)> = ranges.to_vec();
    sorted.sort_unstable();
    let mut out = String::with_capacity(text.len() + ranges.len() * 4);
    let mut at = 0;
    for (start, end) in sorted {
        out.push_str(&text[at..start]);
        out.push_str("[[");
        out.push_str(&text[start..end]);
        out.push_str("]]");
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

static LORE_LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]").expect("lore link pattern")
});

/// The titles every `[[link]]` in `text` names, as written.
pub fn linked_titles(text: &str) -> Vec<String> {
    LORE_LINK
        .captures_iter(text)
        .map(|c| c[1].trim().to_string())
        .collect()
}

/// `text` with its first `[[link]]` whose title is one of `names` (case
/// ignored) turned back into its plain words; `None` when there is none.
pub fn unlink_first(text: &str, names: &[String]) -> Option<String> {
    let wanted: Vec<String> = names.iter().map(|n| n.trim().to_lowercase()).collect();
    let caps = LORE_LINK
        .captures_iter(text)
        .find(|c| wanted.contains(&c[1].trim().to_lowercase()))?;
    let whole = caps.get(0)?;
    let words = caps
        .get(2)
        .map(|m| m.as_str())
        .unwrap_or_else(|| caps.get(1).map(|m| m.as_str()).unwrap_or_default());
    Some(format!(
        "{}{}{}",
        &text[..whole.start()],
        words,
        &text[whole.end()..]
    ))
}

// ---------------------------------------------------------------------------
// Spec 113 US4: a wiki's page links become lore links.

/// A wiki page path as an import records it: no scheme or host, no locale
/// prefix (`/en/`), no query or `#anchor`, no `.md`, no slashes at either
/// end, lower case. `None` for a link that is not to a page of the wiki (an
/// external URL, a mail link, an anchor on the same page, a file).
pub fn normalise_wiki_path(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with('#') || raw.contains("://") || raw.contains(':') {
        return None;
    }
    let raw = raw.split(['#', '?']).next().unwrap_or_default();
    let mut segments: Vec<&str> = raw
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if segments.len() > 1 && is_locale(segments[0]) {
        segments.remove(0);
    }
    let mut path = segments.join("/");
    if let Some(stripped) = path.strip_suffix(".md") {
        path = stripped.to_string();
    }
    if path.is_empty() {
        return None;
    }
    let last = path.rsplit('/').next().unwrap_or_default();
    if last.contains('.') {
        return None;
    }
    Some(path.to_lowercase())
}

fn is_locale(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    match bytes.len() {
        2 => bytes.iter().all(u8::is_ascii_lowercase),
        5 => {
            bytes[..2].iter().all(u8::is_ascii_lowercase)
                && bytes[2] == b'-'
                && bytes[3..].iter().all(u8::is_ascii_alphabetic)
        }
        _ => false,
    }
}

/// The title an unknown page's link asks for: its last path segment, words
/// split on `-` and `_`, each capitalised.
pub fn title_from_path(path: &str) -> String {
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What [`rewrite_wiki_links`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct WikiLinkRewrite {
    pub text: String,
    /// Links rewritten to a known page.
    pub resolved: usize,
    /// Paths no imported page has; their links now ask for a title.
    pub unresolved: Vec<String>,
}

/// `text` with its Markdown links to wiki pages (`[words](/en/a/b#x)`)
/// written as lore links. `resolve` names the title a normalised path
/// became, if any; an unknown path becomes a link to its last segment as a
/// title, so it joins the wanted list. Images, external links and anything
/// in code are left alone.
pub fn rewrite_wiki_links(text: &str, resolve: impl Fn(&str) -> Option<String>) -> WikiLinkRewrite {
    static MD_LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(!?)\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)"#)
            .expect("markdown link pattern")
    });
    static INLINE_CODE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"`[^`\n]*`").expect("inline code"));
    let mut code: Vec<(usize, usize)> = INLINE_CODE
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect();
    code.extend(fence_ranges(text));
    let mut out = WikiLinkRewrite::default();
    let mut result = String::with_capacity(text.len());
    let mut at = 0;
    for caps in MD_LINK.captures_iter(text) {
        let whole = caps.get(0).expect("whole match");
        if !caps[1].is_empty()
            || code
                .iter()
                .any(|(s, e)| whole.start() < *e && whole.end() > *s)
        {
            continue;
        }
        let Some(path) = normalise_wiki_path(&caps[3]) else {
            continue;
        };
        let words = caps[2].replace('|', " ").trim().to_string();
        let title = match resolve(&path) {
            Some(title) => {
                out.resolved += 1;
                title
            }
            None => {
                out.unresolved.push(path.clone());
                title_from_path(&path)
            }
        };
        let title = title.replace(['|', '[', ']'], " ").trim().to_string();
        if title.is_empty() {
            continue;
        }
        result.push_str(&text[at..whole.start()]);
        if words.is_empty() || words.eq_ignore_ascii_case(&title) {
            result.push_str(&format!("[[{title}]]"));
        } else {
            result.push_str(&format!("[[{title}|{words}]]"));
        }
        at = whole.end();
    }
    result.push_str(&text[at..]);
    out.text = result;
    out
}
