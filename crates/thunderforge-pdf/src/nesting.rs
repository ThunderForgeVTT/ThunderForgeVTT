//! How deep a PDF's arrays and dictionaries nest, read off the raw bytes
//! (spec 127 R3).
//!
//! lopdf's parser recurses once per `[` and `<<`. It once had no
//! bound of its own, and a few kilobytes of `[[[[…` overflowed the stack of
//! whichever thread parsed them; it now stops at 100 levels, by dropping the
//! object. This scan runs first: one pass, no allocation, it stops as soon as
//! the depth passes the cap, and it says why the document was refused.
//!
//! It counts what the parser would count and nothing else: brackets inside a
//! literal string `( … )`, a hex string `< … >`, a comment, a stream's body
//! or an inline image's data are not structure. A stream body is skipped by
//! its declared `/Length` when that is a plain number and `endstream`
//! follows it; otherwise by scanning to `endstream`.
//!
//! lopdf does not read a file front to back, though: it starts an object
//! wherever the cross-reference table points, and the repair path wherever
//! a line begins `N G obj`, and either can sit inside what the linear pass
//! skipped. [`file_verdict`] walks each object from every such start too,
//! and [`object_stream_verdict`] does the same for an object stream's
//! decoded payload (`object_streams.rs`, spec 127 follow-up).
//!
//! The same scan serves a page's decoded content stream
//! ([`content_nesting_exceeds`]), with no stream skipping: a content stream
//! holds no streams, and lopdf tokenises an inline image's data like any
//! other operands, so that data is counted too.

/// Whether a whole PDF file nests `[` and `<<` more than `cap` levels deep.
pub(crate) fn nesting_exceeds(bytes: &[u8], cap: usize) -> bool {
    walk(bytes, 0, cap, true, false).too_deep
}

/// Whether a decoded content stream nests more than `cap` levels deep.
pub(crate) fn content_nesting_exceeds(bytes: &[u8], cap: usize) -> bool {
    walk(bytes, 0, cap, false, false).too_deep
}

/// Why a buffer failed [`file_verdict`] or [`object_stream_verdict`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Some object nests past the cap.
    TooDeep,
    /// The objects overlap so much that scanning each one from where a
    /// parser could start it costs more than [`Budget`] allows. No real
    /// file comes near: their objects do not overlap at all.
    Overlapping,
}

/// The whole file, as [`nesting_exceeds`] reads it, and then each object
/// from every place a parser could be sent to start one (spec 127
/// follow-up).
///
/// The linear scan reads the file as written and skips what it takes for a
/// stream body, a string or a comment. lopdf does not read a file that way:
/// it starts an object wherever a cross-reference entry points, and the
/// repair path wherever `N G obj` begins a line, and either can be inside a
/// region the linear scan skipped. Both parse from just after an `obj`
/// keyword, and a cross-reference table's trailer from just after
/// `trailer`. So each occurrence of either word, wherever it is, gets its
/// one object walked too.
pub(crate) fn file_verdict(bytes: &[u8], cap: usize) -> Result<(), Refused> {
    if nesting_exceeds(bytes, cap) {
        return Err(Refused::TooDeep);
    }
    let mut budget = Budget::for_buffer(bytes);
    entry_points(bytes, cap, &mut budget)
}

/// An object stream's decoded payload: read whole, from every offset its
/// index names (where lopdf's `ObjectStream` and our repair path start
/// each object), and from every `obj`/`trailer`, as [`file_verdict`] does.
///
/// `first` is the stream's `/First`. Every number in the index is tried as
/// an offset, not only every second one: lopdf pairs the numbers one way
/// and `repair::objects_within` another, and trying all of them covers
/// both.
pub(crate) fn object_stream_verdict(
    payload: &[u8],
    first: Option<usize>,
    cap: usize,
) -> Result<(), Refused> {
    if nesting_exceeds(payload, cap) {
        return Err(Refused::TooDeep);
    }
    let mut budget = Budget::for_buffer(payload);
    indexed_objects(payload, first, cap, &mut budget)?;
    entry_points(payload, cap, &mut budget)
}

/// Every object an object stream's index can name. `payload` may run past
/// the stream's own end, which only adds starts to try.
///
/// Every run of digits counts, whatever separates them: lopdf also lets a
/// comment do it.
pub(crate) fn indexed_objects(
    payload: &[u8],
    first: Option<usize>,
    cap: usize,
    budget: &mut Budget,
) -> Result<(), Refused> {
    let Some(first) = first else { return Ok(()) };
    let Some(index) = payload.get(..first) else {
        return Ok(());
    };
    budget.charge(index.len())?;
    for token in index.split(|b| !b.is_ascii_digit()) {
        let Some(offset) = std::str::from_utf8(token)
            .ok()
            .and_then(|t| t.parse::<usize>().ok())
            .and_then(|n| first.checked_add(n))
            .filter(|at| *at < payload.len())
        else {
            continue;
        };
        one_object(payload, offset, cap, budget)?;
    }
    Ok(())
}

/// A dictionary a parser could read as an indirect object or a trailer.
pub(crate) struct Found<'a> {
    /// From `<<` to its `>>`.
    pub(crate) dictionary: &'a [u8],
    /// Where the bytes after it start when a `stream` keyword follows: up to
    /// the end of the file, since `/Length` is not to be trusted here.
    pub(crate) body: Option<&'a [u8]>,
}

/// Call `visit` with every dictionary that follows an `obj` or `trailer`,
/// wherever in the file the word is. Run after [`file_verdict`], which bounds
/// how deep each one is and how much they overlap.
pub(crate) fn each_dictionary<'a, E>(
    bytes: &'a [u8],
    mut visit: impl FnMut(Found<'a>) -> Result<(), E>,
) -> Result<(), E> {
    for keyword in [&b"obj"[..], b"trailer"] {
        let mut from = 0;
        while let Some(at) = find(bytes, keyword, from) {
            from = at + keyword.len();
            let start = skip_space_and_comments(bytes, from);
            if !bytes[start..].starts_with(b"<<") {
                continue;
            }
            let end = walk(bytes, start, usize::MAX, false, true).end;
            visit(Found {
                dictionary: &bytes[start..end],
                body: stream_body(bytes, end),
            })?;
        }
    }
    Ok(())
}

/// The bytes after a `stream` keyword at `at`, as lopdf reads one: space and
/// comments before it, blanks and an end of line after it.
fn stream_body(bytes: &[u8], at: usize) -> Option<&[u8]> {
    let keyword = skip_space_and_comments(bytes, at);
    let rest = bytes[keyword..].strip_prefix(b"stream")?;
    let blanks = rest
        .iter()
        .take_while(|b| matches!(b, b' ' | b'\t'))
        .count();
    let rest = &rest[blanks..];
    rest.strip_prefix(b"\r\n")
        .or_else(|| rest.strip_prefix(b"\n"))
        .or_else(|| rest.strip_prefix(b"\r"))
}

/// How many bytes the per-object walks over one buffer may read between
/// them: four times the buffer. Objects in a real file do not overlap, so
/// walking each one reads the buffer about once; overlapping objects (a
/// header inside a string inside an object, over and over) would otherwise
/// cost the square of the file.
pub(crate) struct Budget {
    left: usize,
}

impl Budget {
    pub(crate) fn for_buffer(bytes: &[u8]) -> Self {
        Self {
            left: bytes.len().saturating_mul(4).saturating_add(4096),
        }
    }

    fn charge(&mut self, read: usize) -> Result<(), Refused> {
        self.left = self.left.checked_sub(read).ok_or(Refused::Overlapping)?;
        Ok(())
    }
}

fn entry_points(bytes: &[u8], cap: usize, budget: &mut Budget) -> Result<(), Refused> {
    for keyword in [&b"obj"[..], b"trailer"] {
        let mut from = 0;
        while let Some(at) = find(bytes, keyword, from) {
            from = at + keyword.len();
            one_object(bytes, from, cap, budget)?;
        }
    }
    Ok(())
}

/// Walk the one object a parser would read from `at`, charging what it
/// reads to `budget`.
fn one_object(bytes: &[u8], at: usize, cap: usize, budget: &mut Budget) -> Result<(), Refused> {
    let walked = walk(bytes, at, cap, false, true);
    if walked.too_deep {
        return Err(Refused::TooDeep);
    }
    budget.charge(walked.end.saturating_sub(at).max(1))
}

struct Walked {
    too_deep: bool,
    /// Where the walk stopped.
    end: usize,
}

/// The scan itself, from `start`. With `one_object`, only the object that
/// begins there (after whitespace and comments): nothing when that is not
/// an array or a dictionary, and up to where its nesting closes when it is.
fn walk(bytes: &[u8], start: usize, cap: usize, skip_streams: bool, one_object: bool) -> Walked {
    let n = bytes.len();
    let mut depth = 0usize;
    // The last direct `/Length N` seen: the next stream's body length.
    let mut length: Option<usize> = None;
    let mut i = start;
    if one_object {
        i = skip_space_and_comments(bytes, i);
        let rest = bytes.get(i..).unwrap_or_default();
        if !(rest.starts_with(b"[") || rest.starts_with(b"<<")) {
            return Walked {
                too_deep: false,
                end: i,
            };
        }
    }
    let deep = |end| Walked {
        too_deep: true,
        end,
    };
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
                    return deep(i);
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
                if one_object && depth == 0 {
                    return Walked {
                        too_deep: false,
                        end: i,
                    };
                }
                continue;
            }
            b'[' => {
                depth += 1;
                if depth > cap {
                    return deep(i);
                }
            }
            b']' => {
                depth = depth.saturating_sub(1);
                if one_object && depth == 0 {
                    return Walked {
                        too_deep: false,
                        end: i + 1,
                    };
                }
            }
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
    Walked {
        too_deep: false,
        end: n,
    }
}

/// Past whitespace and `%` comments, as lopdf's `space` reads them.
fn skip_space_and_comments(bytes: &[u8], mut i: usize) -> usize {
    loop {
        i = skip_whitespace(bytes, i);
        if bytes.get(i) != Some(&b'%') {
            return i;
        }
        while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
            i += 1;
        }
    }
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
