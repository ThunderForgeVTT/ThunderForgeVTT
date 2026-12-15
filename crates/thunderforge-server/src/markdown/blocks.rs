//! Spec 108 (research R2): fenced blocks inside a lore entry's Markdown.
//!
//! ```text
//! :::letter            :::secret k3f9az
//! Dear apprentices, …  Behind the door …
//! :::                  :::
//! ```
//!
//! Documents (`letter`, `notice`, `handout`) are in-world papers set apart
//! on the page. A `secret` is a part of an entry only those who run the
//! world see until they reveal it; its key is what a reveal points at.
//!
//! Every reader-facing text goes through [`content_for_reader`] before
//! anything else reads it, so a secret's words never reach a reader who
//! may not see it (FR-028). A fence only counts at the start of a line and
//! outside code; blocks do not nest. An unterminated document is plain
//! text, but an unterminated secret runs to the end of the text: a typo
//! must never publish a secret.

/// The kinds of in-world document a block can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Letter,
    Notice,
    Handout,
}

impl DocKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DocKind::Letter => "letter",
            DocKind::Notice => "notice",
            DocKind::Handout => "handout",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        match word {
            "letter" => Some(DocKind::Letter),
            "notice" => Some(DocKind::Notice),
            "handout" => Some(DocKind::Handout),
            _ => None,
        }
    }
}

/// One stretch of an entry's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Plain(String),
    Document {
        kind: DocKind,
        body: String,
    },
    /// `key` is empty when the writer has not saved it yet.
    Secret {
        key: String,
        body: String,
    },
}

enum Opener {
    Document(DocKind),
    Secret(String),
}

fn opener(line: &str) -> Option<Opener> {
    let rest = line.trim_end().strip_prefix(":::")?;
    let mut words = rest.split_whitespace();
    let kind = words.next()?;
    if kind == "secret" {
        let key = words.next().unwrap_or("");
        if words.next().is_some() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        return Some(Opener::Secret(key.to_ascii_lowercase()));
    }
    if words.next().is_some() {
        return None;
    }
    DocKind::parse(kind).map(Opener::Document)
}

fn is_closer(line: &str) -> bool {
    line.trim_end() == ":::"
}

/// Tracks fenced code (``` or ~~~) so fences inside code stay code.
#[derive(Default)]
struct CodeFence(Option<(char, usize)>);

impl CodeFence {
    /// Feeds a line; true while the line is inside (or opens/closes) code.
    fn feed(&mut self, line: &str) -> bool {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let run = |c: char| trimmed.chars().take_while(|&x| x == c).count();
        match self.0 {
            Some((c, n)) => {
                if indent < 4 && run(c) >= n && trimmed[run(c)..].trim().is_empty() {
                    self.0 = None;
                }
                true
            }
            None => {
                if indent < 4 {
                    for c in ['`', '~'] {
                        let n = run(c);
                        if n >= 3 {
                            self.0 = Some((c, n));
                            return true;
                        }
                    }
                }
                false
            }
        }
    }
}

/// Splits `content` into plain stretches, documents and secrets.
pub fn segments(content: &str) -> Vec<Segment> {
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut code = CodeFence::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if code.feed(line) {
            plain.push_str(line);
            i += 1;
            continue;
        }
        let Some(open) = opener(line) else {
            plain.push_str(line);
            i += 1;
            continue;
        };
        // Find the closer, skipping code inside the block.
        let mut inner = CodeFence::default();
        let mut end = None;
        for (j, candidate) in lines.iter().enumerate().skip(i + 1) {
            if inner.feed(candidate) {
                continue;
            }
            if is_closer(candidate) {
                end = Some(j);
                break;
            }
        }
        let body_end = end.unwrap_or(lines.len());
        let body: String = lines[i + 1..body_end].concat();
        match (open, end) {
            (Opener::Document(kind), Some(_)) => {
                flush(&mut out, &mut plain);
                out.push(Segment::Document { kind, body });
            }
            // Unterminated document: plain text.
            (Opener::Document(_), None) => {
                plain.push_str(line);
                i += 1;
                continue;
            }
            // A secret runs to its closer, or to the end of the text.
            (Opener::Secret(key), _) => {
                flush(&mut out, &mut plain);
                out.push(Segment::Secret { key, body });
            }
        }
        i = end.map_or(lines.len(), |j| j + 1);
    }
    flush(&mut out, &mut plain);
    out
}

fn flush(out: &mut Vec<Segment>, plain: &mut String) {
    if !plain.is_empty() {
        out.push(Segment::Plain(std::mem::take(plain)));
    }
}

fn ensure_newline(s: &mut String) {
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
}

/// Writes segments back as Markdown.
pub fn join(segments: &[Segment]) -> String {
    let mut out = String::new();
    for segment in segments {
        match segment {
            Segment::Plain(text) => out.push_str(text),
            Segment::Document { kind, body } => {
                ensure_newline(&mut out);
                out.push_str(":::");
                out.push_str(kind.as_str());
                out.push('\n');
                out.push_str(body);
                ensure_newline(&mut out);
                out.push_str(":::\n");
            }
            Segment::Secret { key, body } => {
                ensure_newline(&mut out);
                out.push_str(":::secret");
                if !key.is_empty() {
                    out.push(' ');
                    out.push_str(key);
                }
                out.push('\n');
                out.push_str(body);
                ensure_newline(&mut out);
                out.push_str(":::\n");
            }
        }
    }
    out
}

/// The text as `can_see` allows: each secret the reader may not see is
/// gone, fences and all, with nothing left to show it was there.
pub fn content_for_reader(content: &str, can_see: impl Fn(&str) -> bool) -> String {
    if !content.contains(":::") {
        return content.to_string();
    }
    let parts = segments(content);
    if !parts
        .iter()
        .any(|s| matches!(s, Segment::Secret { key, .. } if !can_see(key)))
    {
        return content.to_string();
    }
    let kept: Vec<Segment> = parts
        .into_iter()
        .filter(|s| match s {
            Segment::Secret { key, .. } => can_see(key),
            _ => true,
        })
        .collect();
    join(&kept)
}

/// The keys of every secret in `content`, in order.
pub fn secret_keys(content: &str) -> Vec<String> {
    segments(content)
        .into_iter()
        .filter_map(|s| match s {
            Segment::Secret { key, .. } => Some(key),
            _ => None,
        })
        .collect()
}

/// Gives every secret without a key one (6 lowercase letters and digits),
/// unique within the text, so reveals have something stable to point at.
/// Text without a keyless secret comes back unchanged.
pub fn assign_secret_keys(content: &str) -> String {
    if !content.contains(":::secret") {
        return content.to_string();
    }
    let mut parts = segments(content);
    if !parts
        .iter()
        .any(|s| matches!(s, Segment::Secret { key, .. } if key.is_empty()))
    {
        return content.to_string();
    }
    let mut taken: std::collections::HashSet<String> = parts
        .iter()
        .filter_map(|s| match s {
            Segment::Secret { key, .. } if !key.is_empty() => Some(key.clone()),
            _ => None,
        })
        .collect();
    for part in &mut parts {
        if let Segment::Secret { key, .. } = part
            && key.is_empty()
        {
            let mut fresh = new_key();
            while taken.contains(&fresh) {
                fresh = new_key();
            }
            taken.insert(fresh.clone());
            *key = fresh;
        }
    }
    join(&parts)
}

fn new_key() -> String {
    use rand::RngExt;
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut rng = rand::rng();
    (0..6)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect()
}

/// The text to store when a writer who may not see every secret of
/// `before` saves `sent` (which they wrote from a text without those
/// secrets): their text, with each secret they could not see kept, at the
/// end, so no save ever deletes a secret its writer never saw. A block in
/// `sent` claiming the key of such a secret is dropped for the original.
pub fn keep_unseen_secrets(before: &str, sent: &str, can_see: impl Fn(&str) -> bool) -> String {
    let unseen: Vec<Segment> = segments(before)
        .into_iter()
        .filter(|s| matches!(s, Segment::Secret { key, .. } if !can_see(key)))
        .collect();
    if unseen.is_empty() {
        return sent.to_string();
    }
    let unseen_keys: std::collections::HashSet<&str> = unseen
        .iter()
        .filter_map(|s| match s {
            Segment::Secret { key, .. } if !key.is_empty() => Some(key.as_str()),
            _ => None,
        })
        .collect();
    let mut kept: Vec<Segment> = segments(sent)
        .into_iter()
        .filter(|s| !matches!(s, Segment::Secret { key, .. } if unseen_keys.contains(key.as_str())))
        .collect();
    if let Some(Segment::Plain(last)) = kept.last_mut()
        && !last.ends_with("\n\n")
    {
        ensure_newline(last);
        last.push('\n');
    }
    kept.extend(unseen);
    join(&kept)
}

const OPEN_TOKEN: &str = "TFBLOCKOPEN";
const CLOSE_TOKEN: &str = "TFBLOCKCLOSE";

/// Replaces block fences with tokens that render as their own paragraphs,
/// so the whole text renders once (heading ids stay unique) and the
/// tokens become the blocks' wrappers afterwards. Returns the text and
/// each block's opening tag, in order.
pub(crate) fn tokenize(content: &str) -> (String, Vec<String>) {
    if !content.contains(":::") {
        return (content.to_string(), Vec::new());
    }
    let mut out = String::new();
    let mut opens = Vec::new();
    let mut doc_number = 0usize;
    for segment in segments(content) {
        let (open, body) = match segment {
            Segment::Plain(text) => {
                out.push_str(&text);
                continue;
            }
            Segment::Document { kind, body } => {
                let tag = format!(
                    "<aside class=\"lore-doc lore-doc-{}\" data-doc=\"{doc_number}\">",
                    kind.as_str()
                );
                doc_number += 1;
                (tag, body)
            }
            Segment::Secret { key, body } => (
                format!("<div class=\"lore-secret\" data-secret=\"{key}\">"),
                body,
            ),
        };
        let index = opens.len();
        opens.push(open);
        ensure_newline(&mut out);
        out.push_str(&format!("\n{OPEN_TOKEN}{index}X\n\n"));
        out.push_str(&body);
        ensure_newline(&mut out);
        out.push_str(&format!("\n{CLOSE_TOKEN}{index}X\n\n"));
    }
    (out, opens)
}

/// Turns the tokens `tokenize` left in rendered HTML into the blocks'
/// wrappers. The tags are built here from fixed words and checked keys,
/// so they are safe to add after sanitizing.
pub(crate) fn untokenize(html: &str, opens: &[String]) -> String {
    let mut out = html.to_string();
    for (index, open) in opens.iter().enumerate() {
        let open_token = format!("{OPEN_TOKEN}{index}X");
        let close_token = format!("{CLOSE_TOKEN}{index}X");
        let close_tag = if open.starts_with("<aside") {
            "</aside>"
        } else {
            "</div>"
        };
        let open_p = format!("<p>{open_token}</p>");
        let close_p = format!("<p>{close_token}</p>");
        // Wrap only when both ends came out as their own paragraphs, so the
        // wrapper never leaves a tag unclosed.
        if out.matches(&open_p).count() == 1 && out.matches(&close_p).count() == 1 {
            out = out.replace(&open_p, open).replace(&close_p, close_tag);
        }
        out = out.replace(&open_token, "").replace(&close_token, "");
    }
    out
}

#[cfg(test)]
#[path = "blocks_tests.rs"]
mod tests;
