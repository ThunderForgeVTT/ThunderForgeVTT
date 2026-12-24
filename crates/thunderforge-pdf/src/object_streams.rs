//! Object streams, checked before lopdf expands them (spec 127 follow-up).
//!
//! A PDF 1.5 object stream (`/Type /ObjStm`) carries other objects,
//! usually compressed. lopdf inflates every one as it loads the file, with
//! no bound on the inflated size, and parses the objects in it with the
//! same unbounded recursion the raw-byte scan guards against. The scan
//! sees only the compressed bytes. So before the real load:
//!
//! 1. the file is loaded once with every object stream held back, renamed
//!    so lopdf does not expand it (top-level objects are already safe to
//!    parse: [`crate::nesting::file_verdict`] has been over them). If that
//!    load fails, the repaired bytes are tried, as [`crate::Document::from_bytes`]
//!    would;
//! 2. each held stream's payload is decoded the way lopdf would decode it,
//!    Flate inflated here within [`inflate_limit`] for the whole document;
//! 3. the payload gets [`crate::nesting::object_stream_verdict`].
//!
//! A payload lopdf would decode some other way (LZW, ASCII85, a PNG
//! predictor) is refused rather than decoded here: no writer we have seen
//! puts an object stream through anything but plain Flate, and decoding
//! those means a second implementation to keep in step with lopdf's.

use std::io::Read;

use lopdf::{Dictionary, Object, ObjectId, Stream};

use crate::nesting::{Refused, object_stream_verdict};
use crate::{Limits, MAX_NESTING, PdfError, repair};

/// How many object streams a document may hold. Writers pack about a
/// hundred objects into each, so this is some 25 000 objects; a character
/// sheet has a few hundred, and each stream costs a decoder and a scan.
pub(crate) const MAX_OBJECT_STREAMS: usize = 256;

/// The ceiling on [`inflate_limit`], whatever a caller's `max_bytes`.
const MAX_INFLATED: usize = 64 * 1024 * 1024;

/// The name a held object stream's `/Type` is changed to.
const HELD: &[u8] = b"ThunderForgeHeldObjStm";

/// How many bytes all of a document's object streams may inflate to
/// together: the caller's own file-size limit (10 MiB by default), capped
/// at 64 MiB.
///
/// An object stream holds only dictionaries, arrays, numbers and strings,
/// never a stream: the document's structure, not its fonts, images or page
/// contents, which are most of any real file. Structure the size of the
/// whole file limit is already far past any sheet's, and lopdf turns it
/// into object trees several times its size, so the bound is on memory as
/// much as on time. A zip bomb deflates a thousand to one; this stops it
/// at the limit instead of at the end.
pub(crate) fn inflate_limit(limits: Limits) -> usize {
    limits.max_bytes.min(MAX_INFLATED)
}

/// Every object stream in `bytes`, decoded within bounds and scanned.
pub(crate) fn check(bytes: &[u8], limits: Limits) -> Result<(), PdfError> {
    // A file neither load can open is reported by the real load.
    let Some(probe) = load_holding(bytes)
        .or_else(|| repair::rebuild_xref(bytes).and_then(|repaired| load_holding(&repaired)))
    else {
        return Ok(());
    };
    let streams: Vec<&Stream> = probe
        .objects
        .values()
        .filter_map(|object| match object {
            Object::Stream(stream) if stream.dict.type_is(HELD) => Some(stream),
            _ => None,
        })
        .collect();
    if streams.len() > MAX_OBJECT_STREAMS {
        return Err(PdfError::Unreadable(format!(
            "the document has {} object streams, over the limit of {MAX_OBJECT_STREAMS}",
            streams.len()
        )));
    }
    let limit = inflate_limit(limits);
    let mut inflated = 0usize;
    for stream in streams {
        let decoded;
        let payload: &[u8] = match decoding(stream) {
            Decoding::Raw => &stream.content,
            Decoding::Empty => &[],
            Decoding::Flate => {
                decoded = inflate(&stream.content, limit - inflated).map_err(|over| {
                    PdfError::TooLarge {
                        bytes: inflated.saturating_add(over),
                        limit,
                    }
                })?;
                inflated += decoded.len();
                &decoded
            }
            Decoding::Unchecked => {
                return Err(PdfError::Unreadable(
                    "an object stream is encoded in a way this reader does not check".into(),
                ));
            }
        };
        let first = stream
            .dict
            .get(b"First")
            .and_then(Object::as_i64)
            .ok()
            .and_then(|first| usize::try_from(first).ok());
        object_stream_verdict(payload, first, MAX_NESTING).map_err(|refused| match refused {
            Refused::TooDeep => PdfError::TooDeeplyNested,
            Refused::Overlapping => PdfError::Unreadable(
                "an object stream's objects overlap past what this reader checks".into(),
            ),
        })?;
    }
    Ok(())
}

fn load_holding(bytes: &[u8]) -> Option<lopdf::Document> {
    lopdf::Reader {
        buffer: bytes,
        document: lopdf::Document::new(),
    }
    .read(Some(hold))
    .ok()
}

/// lopdf's load filter: rename an object stream's type so the load keeps it
/// as an ordinary stream instead of expanding it. lopdf keeps the object it
/// passed in; only a `None` (drop it) would matter, so the returned object
/// is a placeholder.
fn hold(id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)> {
    if let Object::Stream(stream) = object
        && stream.dict.type_is(b"ObjStm")
    {
        stream.dict.set("Type", Object::Name(HELD.to_vec()));
    }
    Some((id, Object::Null))
}

/// What lopdf's `Stream::decompressed_content` would make of a stream, for
/// `ObjectStream::new`, which parses the raw bytes when decoding fails.
#[derive(Debug, PartialEq, Eq)]
enum Decoding {
    /// lopdf would fail to decode it, and parse the bytes as stored.
    Raw,
    /// `/Filter []`: lopdf decodes it to nothing.
    Empty,
    /// Plain Flate, inflated here.
    Flate,
    /// Something lopdf decodes and this does not.
    Unchecked,
}

fn decoding(stream: &Stream) -> Decoding {
    const DECODED_BY_LOPDF: [&[u8]; 3] = [b"FlateDecode", b"LZWDecode", b"ASCII85Decode"];
    if stream.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image") {
        return Decoding::Raw;
    }
    let Some(filters) = filters(&stream.dict) else {
        return Decoding::Raw;
    };
    // lopdf gives up on the whole chain at the first filter it lacks.
    if filters.iter().any(|f| !DECODED_BY_LOPDF.contains(f)) {
        return Decoding::Raw;
    }
    match filters.as_slice() {
        [] => Decoding::Empty,
        [only] if *only == b"FlateDecode" && !predicted(&stream.dict) => Decoding::Flate,
        _ => Decoding::Unchecked,
    }
}

/// `/Filter` as lopdf reads it: a name, or an array of nothing but names.
fn filters(dict: &Dictionary) -> Option<Vec<&[u8]>> {
    match dict.get(b"Filter").ok()? {
        Object::Name(name) => Some(vec![name.as_slice()]),
        Object::Array(items) => items.iter().map(|item| item.as_name().ok()).collect(),
        _ => None,
    }
}

/// Whether lopdf would run a PNG predictor over the inflated bytes.
fn predicted(dict: &Dictionary) -> bool {
    dict.get(b"DecodeParms")
        .and_then(Object::as_dict)
        .ok()
        .and_then(|params| params.get(b"Predictor").and_then(Object::as_i64).ok())
        .is_some_and(|predictor| (10..=15).contains(&predictor))
}

/// Inflate `input`, or `Err` with how far it got once past `room` bytes.
/// Like lopdf, a corrupt stream yields what inflated before the error.
fn inflate(input: &[u8], room: usize) -> Result<Vec<u8>, usize> {
    let mut decoder = flate2::read::ZlibDecoder::new(input);
    let mut out = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match decoder.read(&mut chunk) {
            Ok(0) | Err(_) => return Ok(out),
            Ok(read) => {
                let total = out.len() + read;
                if total > room {
                    return Err(total);
                }
                out.extend_from_slice(&chunk[..read]);
            }
        }
    }
}
