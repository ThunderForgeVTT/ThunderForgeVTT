//! Spec 127 (US4, T045): the budgets every Markdown parse goes through.
//!
//! `comrak` builds one node per container, so a line of 50 000 `>` is a
//! tree 50 000 deep, and each later walk over it (rendering, sanitising,
//! collecting text) pays for that depth. Two budgets keep a parse bounded
//! (`contracts/budgets.md`, Content):
//!
//! - input over [`MAX_MARKDOWN_BYTES`] is refused before any parsing;
//! - a line that opens more than [`MAX_CONTAINER_DEPTH`] block quotes or list
//!   items is flattened: the first marker past the budget is escaped, so it
//!   and everything after it on that line read as text at depth 32.
//!
//! The pre-scan is one pass over the bytes. Nesting that builds across
//! lines (each line indented further) needs quadratic input to get deep, so
//! the size budget already bounds it to a few hundred levels. A fenced code
//! line with more than 32 leading `>` or bullets shows one `\` too; that is
//! the price of not parsing to find out.

use std::borrow::Cow;

/// Largest Markdown text parsed, in bytes.
pub const MAX_MARKDOWN_BYTES: usize = 256 * 1024;

/// Most block quotes and list items one line may open.
pub const MAX_CONTAINER_DEPTH: usize = 32;

/// The text was over [`MAX_MARKDOWN_BYTES`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("This text is larger than 256 KiB and can't be read; split it into smaller entries.")]
pub struct TooLarge {
    pub bytes: usize,
}

/// `markdown` as it may be parsed: refused when too large, and with any line
/// nesting past [`MAX_CONTAINER_DEPTH`] flattened. Borrowed when nothing
/// needed flattening, which is every real document.
pub fn bound(markdown: &str) -> Result<Cow<'_, str>, TooLarge> {
    if markdown.len() > MAX_MARKDOWN_BYTES {
        return Err(TooLarge {
            bytes: markdown.len(),
        });
    }
    let mut cuts: Vec<usize> = Vec::new();
    let mut start = 0;
    for line in markdown.split_inclusive('\n') {
        if let Some(at) = marker_past_budget(line.as_bytes()) {
            cuts.push(start + at);
        }
        start += line.len();
    }
    if cuts.is_empty() {
        return Ok(Cow::Borrowed(markdown));
    }
    crate::resilience::refusal::Refusal::new(
        crate::resilience::refusal::RefusalReason::Nesting,
        MAX_CONTAINER_DEPTH as u64,
    )
    .count();
    let mut out = String::with_capacity(markdown.len() + cuts.len());
    let mut from = 0;
    for at in cuts {
        out.push_str(&markdown[from..at]);
        out.push('\\');
        from = at;
    }
    out.push_str(&markdown[from..]);
    Ok(Cow::Owned(out))
}

/// The byte offset of the container marker that would open level
/// `MAX_CONTAINER_DEPTH + 1` on this line, if there is one. Every marker is
/// ASCII, so the offset is a char boundary.
fn marker_past_budget(line: &[u8]) -> Option<usize> {
    let mut depth = 0;
    let mut i = 0;
    loop {
        while i < line.len() && (line[i] == b' ' || line[i] == b'\t') {
            i += 1;
        }
        let len = marker_len(&line[i..])?;
        if depth == MAX_CONTAINER_DEPTH {
            return Some(i);
        }
        depth += 1;
        i += len;
    }
}

/// The length of the container marker at the start of `rest`: `>`, a bullet
/// (`-`, `*`, `+`) followed by a space, tab or line end, or an ordered
/// marker (one to nine digits then `.` or `)`) followed by the same.
fn marker_len(rest: &[u8]) -> Option<usize> {
    let spaced = |at: usize| matches!(rest.get(at), None | Some(b' ' | b'\t' | b'\n' | b'\r'));
    match rest.first()? {
        b'>' => Some(1),
        b'-' | b'*' | b'+' if spaced(1) => Some(1),
        b'0'..=b'9' => {
            let digits = rest
                .iter()
                .take(10)
                .take_while(|b| b.is_ascii_digit())
                .count();
            let ok =
                digits <= 9 && matches!(rest.get(digits), Some(b'.' | b')')) && spaced(digits + 1);
            ok.then_some(digits + 1)
        }
        _ => None,
    }
}
