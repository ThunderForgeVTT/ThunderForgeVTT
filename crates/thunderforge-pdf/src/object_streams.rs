//! Object streams, checked before lopdf expands them (spec 127 follow-up).
//!
//! A PDF 1.5 object stream (`/Type /ObjStm`) carries other objects,
//! usually compressed, and the raw-byte scan sees only the compressed
//! bytes. lopdf bounds what one stream may inflate to
//! ([`lopdf::LoadOptions::max_decompressed_size`]) but not how many there
//! are nor what they come to together, and it reaches them by several
//! routes: the cross-reference table, a stream's indirect `/Length`, its own
//! rebuild of a broken table, and our repair.
//!
//! So nothing here depends on the route. Every place a parser could start an
//! object is looked at ([`crate::nesting::each_dictionary`]), and every
//! stream found there with a `/First` key is taken for an object stream,
//! because lopdf cannot expand one without it and does not always ask for
//! the `/Type`. Each one's payload is decoded within [`inflate_limit`] for
//! the whole document and given
//! [`crate::nesting::object_stream_verdict`].
//!
//! `/Length` is ignored: Flate data ends itself, and a payload cut shorter
//! is a prefix of the one checked.
//!
//! A payload lopdf would decode some other way (LZW, Brotli, a predictor) is
//! refused rather than decoded here: no writer we have seen puts an object
//! stream through anything but plain Flate.

use std::io::Read;

use lopdf::{Dictionary, Object};

use crate::nesting::{
    Budget, Found, Refused, each_dictionary, indexed_objects, object_stream_verdict,
};
use crate::{Limits, MAX_NESTING, PdfError};

/// How many object streams a document may hold. Writers pack about a
/// hundred objects into each, so this is some 25 000 objects; a character
/// sheet has a few hundred, and each stream costs a decoder and a scan.
pub(crate) const MAX_OBJECT_STREAMS: usize = 256;

/// The ceiling on [`inflate_limit`], whatever a caller's `max_bytes`.
const MAX_INFLATED: usize = 64 * 1024 * 1024;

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
///
/// Also where an encrypted document is refused: lopdf tries the empty
/// password, and what it would then inflate is not what is in the file.
pub(crate) fn check(bytes: &[u8], limits: Limits) -> Result<(), PdfError> {
    let mut streams: Vec<(Dictionary, &[u8])> = Vec::new();
    let mut encrypted = false;
    each_dictionary(bytes, |found: Found<'_>| {
        if !may_have_key(found.dictionary, b"First") && !may_have_key(found.dictionary, b"Encrypt")
        {
            return Ok(());
        }
        // lopdf reads a dictionary here with the same parser it loads the
        // file with, so what it cannot read here it should not load either;
        // a stream is refused rather than left to that.
        let Some(dictionary) = parse(found.dictionary) else {
            return match found.body {
                Some(_) => Err(PdfError::Unreadable(
                    "a stream's dictionary cannot be read".into(),
                )),
                None => Ok(()),
            };
        };
        encrypted |= dictionary.has(b"Encrypt");
        if let Some(body) = found.body
            && dictionary.has(b"First")
        {
            if streams.len() == MAX_OBJECT_STREAMS {
                return Err(PdfError::Unreadable(format!(
                    "the document has more than {MAX_OBJECT_STREAMS} object streams"
                )));
            }
            streams.push((dictionary, body));
        }
        Ok(())
    })?;
    if encrypted {
        return Err(PdfError::Encrypted);
    }

    let limit = inflate_limit(limits);
    let mut inflated = 0usize;
    let mut raw_budget = Budget::for_buffer(bytes);
    for (dictionary, body) in streams {
        let first = dictionary
            .get(b"First")
            .and_then(Object::as_i64)
            .ok()
            .and_then(|first| usize::try_from(first).ok());
        match decoding(&dictionary) {
            // The bytes are the file's own, which `file_verdict` has been
            // over; only the starts its index names are new.
            Decoding::Raw => indexed_objects(body, first, MAX_NESTING, &mut raw_budget),
            Decoding::Flate => {
                let payload =
                    inflate(body, limit - inflated).map_err(|over| PdfError::TooLarge {
                        bytes: inflated.saturating_add(over),
                        limit,
                    })?;
                inflated += payload.len();
                object_stream_verdict(&payload, first, MAX_NESTING)
            }
            Decoding::Unchecked => {
                return Err(PdfError::Unreadable(
                    "an object stream is encoded in a way this reader does not check".into(),
                ));
            }
        }
        .map_err(|refused| match refused {
            Refused::TooDeep => PdfError::TooDeeplyNested,
            Refused::Overlapping => PdfError::Unreadable(
                "an object stream's objects overlap past what this reader checks".into(),
            ),
        })?;
    }
    Ok(())
}

/// Whether a dictionary's bytes could hold `key`: spelled out, or with any
/// byte of a name written as `#xx`.
fn may_have_key(dictionary: &[u8], key: &[u8]) -> bool {
    dictionary.contains(&b'#') || dictionary.windows(key.len()).any(|window| window == key)
}

/// A dictionary's bytes, read by lopdf as the operand of a content stream's
/// one operator: the only door to its object parser that needs no document
/// around it.
fn parse(dictionary: &[u8]) -> Option<Dictionary> {
    let mut content = dictionary.to_vec();
    content.extend_from_slice(b" x");
    let mut operations = lopdf::content::Content::decode(&content).ok()?.operations;
    match operations.first_mut()?.operands.pop()? {
        Object::Dictionary(dictionary) => Some(dictionary),
        _ => None,
    }
}

/// How lopdf's `ObjectStream` would decode a stream's payload.
#[derive(Debug, PartialEq, Eq)]
enum Decoding {
    /// No filter: the bytes as stored.
    Raw,
    /// Plain Flate, inflated here.
    Flate,
    /// Anything else, which this does not decode.
    Unchecked,
}

fn decoding(dictionary: &Dictionary) -> Decoding {
    let filter = match dictionary.get(b"Filter") {
        Err(_) => return Decoding::Raw,
        Ok(Object::Array(items)) => match items.as_slice() {
            [] => return Decoding::Raw,
            [only] => only,
            _ => return Decoding::Unchecked,
        },
        Ok(only) => only,
    };
    match filter.as_name() {
        Ok(b"FlateDecode" | b"Fl") if !predicted(dictionary) => Decoding::Flate,
        _ => Decoding::Unchecked,
    }
}

/// Whether lopdf might run a predictor over the inflated bytes: any set of
/// parameters, alone or in an array, that names one other than 1 (none).
fn predicted(dictionary: &Dictionary) -> bool {
    fn plain(parameters: &Object) -> bool {
        match parameters {
            Object::Null => true,
            Object::Dictionary(parameters) => match parameters.get(b"Predictor") {
                Err(_) => true,
                Ok(predictor) => predictor.as_i64().ok() == Some(1),
            },
            _ => false,
        }
    }
    match dictionary.get(b"DecodeParms") {
        Err(_) => false,
        Ok(Object::Array(items)) => !items.iter().all(plain),
        Ok(parameters) => !plain(parameters),
    }
}

/// Inflate `input`, or `Err` with how far it got once past `room` bytes.
/// Like lopdf, a corrupt stream yields what inflated before the error, and
/// one with no usable zlib wrapper is tried again as bare deflate.
fn inflate(input: &[u8], room: usize) -> Result<Vec<u8>, usize> {
    let wrapped = read_up_to(flate2::read::ZlibDecoder::new(input), room)?;
    match input.get(2..) {
        Some(bare) if wrapped.is_empty() => {
            read_up_to(flate2::read::DeflateDecoder::new(bare), room)
        }
        _ => Ok(wrapped),
    }
}

fn read_up_to(mut decoder: impl Read, room: usize) -> Result<Vec<u8>, usize> {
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
