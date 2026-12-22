//! How deep a PDF's arrays and dictionaries nest, read off the raw bytes
//! (spec 127 R3).
//!
//! lopdf's parser recurses once per `[` and `<<` with no bound of its own, so
//! a few kilobytes of `[[[[…` overflow the stack of whichever thread parses
//! them. This scan runs first: one pass, no allocation, and it stops as soon
//! as the depth passes the cap.
//!
//! It counts what the parser would count and nothing else: brackets inside a
//! literal string `( … )`, a hex string `< … >`, a comment, a stream's body
//! or an inline image's data are not structure. A stream body is skipped by
//! its declared `/Length` when that is a plain number and `endstream`
//! follows it; otherwise by scanning to `endstream`.
//!
//! The same scan serves a page's decoded content stream
//! ([`content_nesting_exceeds`]), with no stream skipping: a content stream
//! holds no streams, and lopdf tokenises an inline image's data like any
//! other operands, so that data is counted too.

/// Whether a whole PDF file nests `[` and `<<` more than `cap` levels deep.
pub(crate) fn nesting_exceeds(bytes: &[u8], cap: usize) -> bool {
    scan(bytes, cap, true)
}

/// Whether a decoded content stream nests more than `cap` levels deep.
pub(crate) fn content_nesting_exceeds(bytes: &[u8], cap: usize) -> bool {
    scan(bytes, cap, false)
}

fn scan(bytes: &[u8], cap: usize, skip_streams: bool) -> bool {
    let n = bytes.len();
    let mut depth = 0usize;
    // The last direct `/Length N` seen: the next stream's body length.
    let mut length: Option<usize> = None;
    let mut i = 0;
    while i < n {
        match bytes[i] {
            b'%' => {
                while i < n && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
                continue;
            }
            b'(' => {
                i = skip_literal_string(bytes, i);
                continue;
            }
            b'<' if bytes.get(i + 1) == Some(&b'<') => {
                depth += 1;
                if depth > cap {
                    return true;
                }
                i += 2;
                continue;
            }
            b'<' => {
                // A hex string runs to the next `>`.
                i = match find(bytes, b">", i + 1) {
                    Some(end) => end + 1,
                    None => n,
                };
                continue;
            }
            b'>' if bytes.get(i + 1) == Some(&b'>') => {
                depth = depth.saturating_sub(1);
                i += 2;
                continue;
            }
            b'[' => {
                depth += 1;
                if depth > cap {
                    return true;
                }
            }
            b']' => depth = depth.saturating_sub(1),
            b'/' if skip_streams && keyword_at(bytes, i, b"/Length") => {
                let (value, next) = direct_length(bytes, i + b"/Length".len());
                length = value;
                i = next;
                continue;
            }
            b's' if skip_streams && keyword_at(bytes, i, b"stream") => {
                if let Some(next) = skip_stream(bytes, i + b"stream".len(), length.take()) {
                    i = next;
                    continue;
                }
                // No `endstream` anywhere: read on as if it were not a
                // stream, so a truncated file cannot hide what follows.
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

fn is_boundary(byte: u8) -> bool {
    is_whitespace(byte)
        || matches!(
            byte,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

/// `keyword` at `at`, as a whole token: a boundary (or the start) before it
/// and a boundary (or the end) after.
fn keyword_at(bytes: &[u8], at: usize, keyword: &[u8]) -> bool {
    bytes[at..].starts_with(keyword)
        && (at == 0 || keyword[0] == b'/' || is_boundary(bytes[at - 1]))
        && bytes
            .get(at + keyword.len())
            .is_none_or(|b| is_boundary(*b))
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|p| p + from)
}

/// Past the `)` that closes the literal string opening at `at`. Parens nest
/// and a backslash escapes the next byte.
fn skip_literal_string(bytes: &[u8], at: usize) -> usize {
    let mut level = 0usize;
    let mut i = at;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'(' => level += 1,
            b')' => {
                level -= 1;
                if level == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn skip_whitespace(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && is_whitespace(bytes[i]) {
        i += 1;
    }
    i
}

fn digits(bytes: &[u8], i: usize) -> usize {
    bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count()
}

/// After `/Length`: the number, if it is a direct one (`/Length 42`, not
/// `/Length 5 0 R`), and where scanning resumes.
fn direct_length(bytes: &[u8], at: usize) -> (Option<usize>, usize) {
    let start = skip_whitespace(bytes, at);
    let count = digits(bytes, start);
    if count == 0 {
        return (None, at);
    }
    let end = start + count;
    let value = std::str::from_utf8(&bytes[start..end])
        .ok()
        .and_then(|s| s.parse().ok());
    // `N G R` is a reference.
    let generation = skip_whitespace(bytes, end);
    let generation_digits = digits(bytes, generation);
    if generation_digits > 0 {
        let r = skip_whitespace(bytes, generation + generation_digits);
        if keyword_at(bytes, r, b"R") {
            return (None, r + 1);
        }
    }
    (value, end)
}

/// Past the `endstream` of a stream whose keyword ends at `at`, or `None`
/// when there is no `endstream` at all.
fn skip_stream(bytes: &[u8], at: usize, length: Option<usize>) -> Option<usize> {
    let body = match bytes.get(at..) {
        Some([b'\r', b'\n', ..]) => at + 2,
        Some([b'\n' | b'\r', ..]) => at + 1,
        _ => at,
    };
    if let Some(length) = length
        && let Some(after) = body.checked_add(length)
        && after <= bytes.len()
    {
        let end = skip_whitespace(bytes, after);
        if bytes[end..].starts_with(b"endstream") {
            return Some(end + b"endstream".len());
        }
    }
    find(bytes, b"endstream", body).map(|end| end + b"endstream".len())
}
