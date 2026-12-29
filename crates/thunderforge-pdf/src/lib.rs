//! Reading a PDF: text, where it sits, and what it looks like.
//!
//! Knows nothing about games. It takes a document and yields text runs with
//! the position and styling needed to tell a heading from a value from a
//! table cell (spec 048 FR-001a), and everything above it — a character
//! sheet reader, a statblock reader, one day a source book — is a matter of
//! asking what sits at a given anchor.
//!
//! # Why not the table of contents
//!
//! Because most books do not have one. Measured against a 405-document
//! library of real tabletop PDFs, **132 have a PDF outline at all** — a third.
//! Of those, one in seven has headings the extractor mangles into
//! `"CALENDA R A N D TI M E"`, because the designer letter-spaced the title
//! and the spacing survives as literal spaces.
//!
//! So structure is derived from layout: a heading is text that is bigger, or
//! bolder, than the body around it. That works on the other two thirds too.
//!
//! # Why not Poppler
//!
//! `pdftotext` is excellent and is what `sorting-hat` uses to skim this same
//! corpus. It is also an external binary, which would make Poppler a
//! deployment dependency of the server, and it yields plain text — the one
//! thing this crate exists to go beyond.

mod cmap;
mod content;
mod font;
mod nesting;
mod object_streams;
mod page;
mod repair;
mod text;

#[cfg(test)]
#[path = "bounds_tests.rs"]
mod bounds_tests;
#[cfg(test)]
#[path = "nesting_tests.rs"]
mod nesting_tests;
#[cfg(test)]
#[path = "object_stream_tests.rs"]
mod object_stream_tests;
#[cfg(test)]
mod test_pdf;

pub use cmap::ToUnicode;
pub use content::{Operand, Operation, operations};
pub use font::{FontInfo, FontMap};
#[cfg(test)]
pub(crate) use nesting::nesting_exceeds;
pub use page::{Page, PageGeometry, pages};
pub use text::{TextRun, TextState, runs_on_page};

use std::path::Path;

/// What went wrong reading a document.
#[derive(Debug)]
pub enum PdfError {
    /// The file could not be opened or is not a PDF this parser understands.
    Unreadable(String),
    /// The document opened, but a specific page could not be read. Carries
    /// the page number so a caller can report which — a book with one broken
    /// page is still worth reading.
    Page { page: u32, reason: String },
    /// The document is password-protected. Nothing in it can be read
    /// without the password, and this crate never asks for one.
    Encrypted,
    /// The file is bigger than the caller allows. Checked before parsing,
    /// so an oversized file costs nothing to refuse.
    TooLarge { bytes: usize, limit: usize },
    /// The document has more pages than the caller allows. Checked once the
    /// page tree is known and before any page's content is read.
    TooManyPages { pages: u32, limit: u32 },
    /// The document nests arrays and dictionaries deeper than
    /// [`MAX_NESTING`]. Checked on the raw bytes before parsing, because the
    /// parser recurses once per level and a hostile file can nest deep enough
    /// to overflow the stack (spec 127 R3).
    TooDeeplyNested,
}

/// How deep `[` and `<<` may nest in a document a person hands over. Real
/// documents nest a handful of levels; a page tree or an outline a few more.
pub const MAX_NESTING: usize = 64;

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdfError::Unreadable(why) => write!(f, "could not read the document: {why}"),
            PdfError::Page { page, reason } => write!(f, "page {page}: {reason}"),
            PdfError::Encrypted => {
                write!(f, "the document is protected by a password")
            }
            PdfError::TooLarge { bytes, limit } => {
                write!(f, "the file is {bytes} bytes, over the limit of {limit}")
            }
            PdfError::TooManyPages { pages, limit } => {
                write!(
                    f,
                    "the document has {pages} pages, over the limit of {limit}"
                )
            }
            PdfError::TooDeeplyNested => write!(
                f,
                "This PDF nests deeper than {MAX_NESTING} levels and can't be read."
            ),
        }
    }
}

impl std::error::Error for PdfError {}

/// How much of a document a caller is willing to read.
///
/// A character sheet is a few pages and a few hundred kilobytes; a book is
/// neither, and a hostile upload could be anything. A caller that takes files
/// from people states its bounds, and [`Document::from_bytes_bounded`] holds
/// the document to them before doing any real work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_bytes: usize,
    pub max_pages: u32,
}

impl Default for Limits {
    /// Ten megabytes and twenty pages: generous for a character sheet.
    fn default() -> Self {
        Self {
            max_bytes: 10 * 1024 * 1024,
            max_pages: 20,
        }
    }
}

/// An open document.
pub struct Document {
    inner: lopdf::Document,
    repaired: bool,
}

impl Document {
    /// Open a PDF from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, PdfError> {
        let bytes = std::fs::read(path).map_err(|e| PdfError::Unreadable(e.to_string()))?;
        Self::from_bytes(&bytes)
    }

    /// Open a PDF already in memory.
    ///
    /// A document whose cross-reference table is unusable is repaired and
    /// tried again — see [`repair`]. That is not an edge case: 37% of a real
    /// 246-book library fails to open without it.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PdfError> {
        Self::load(bytes, lopdf::DEFAULT_MAX_DECOMPRESSED_SIZE)
    }

    /// `max_inflated` bounds each object and cross-reference stream lopdf
    /// inflates while it loads.
    fn load(bytes: &[u8], max_inflated: usize) -> Result<Self, PdfError> {
        let parse = |bytes: &[u8]| {
            lopdf::Document::load_mem_with_options(
                bytes,
                lopdf::LoadOptions {
                    max_decompressed_size: Some(max_inflated),
                    ..Default::default()
                },
            )
        };
        match parse(bytes) {
            // lopdf mends some damaged tables itself, and says so.
            Ok(inner) => Ok(Self {
                repaired: inner.xref_recovery.is_some(),
                inner,
            }),
            Err(first) => {
                let Some(repaired) = repair::rebuild_xref(bytes) else {
                    return Err(PdfError::Unreadable(first.to_string()));
                };
                let mut inner = parse(&repaired)
                    // The original complaint, not the repaired one: "invalid
                    // file trailer" says what is wrong with the document a
                    // person has, and a second failure after repair is this
                    // crate running out of ideas rather than new information.
                    .map_err(|_| PdfError::Unreadable(first.to_string()))?;
                // A rebuilt table opens the file; it does not necessarily
                // make it readable. A scan of the bytes cannot see objects
                // that live compressed inside other objects, and for many
                // books the page tree is one of them.
                repair::absorb_object_streams(&mut inner);
                Ok(Self {
                    inner,
                    repaired: true,
                })
            }
        }
    }

    /// Open a PDF a person handed over, within `limits`.
    ///
    /// The size and the nesting depth ([`MAX_NESTING`]) are checked before
    /// parsing, encryption and the page count as soon as the document opens,
    /// and no page's content is read here. The depth is checked everywhere
    /// lopdf can start an object, the repair path's starts included, and
    /// inside object streams, which are inflated within
    /// `object_streams::inflate_limit` first.
    pub fn from_bytes_bounded(bytes: &[u8], limits: Limits) -> Result<Self, PdfError> {
        if bytes.len() > limits.max_bytes {
            return Err(PdfError::TooLarge {
                bytes: bytes.len(),
                limit: limits.max_bytes,
            });
        }
        nesting::file_verdict(bytes, MAX_NESTING).map_err(|refused| match refused {
            nesting::Refused::TooDeep => PdfError::TooDeeplyNested,
            nesting::Refused::Overlapping => PdfError::Unreadable(
                "the document's objects overlap past what this reader checks".into(),
            ),
        })?;
        // What the scan above cannot see: compressed object streams, decoded
        // here within bounds and scanned the same way before lopdf expands
        // them (spec 127 follow-up).
        object_streams::check(bytes, limits)?;
        let document = Self::load(bytes, object_streams::inflate_limit(limits))?;
        if document.inner.is_encrypted() || document.inner.was_encrypted() {
            return Err(PdfError::Encrypted);
        }
        let pages = u32::try_from(document.page_count()).unwrap_or(u32::MAX);
        if pages > limits.max_pages {
            return Err(PdfError::TooManyPages {
                pages,
                limit: limits.max_pages,
            });
        }
        Ok(document)
    }

    /// Whether the document's cross-reference table was damaged and had to be
    /// mended to open it. Worth telling a person: the document may be missing
    /// something.
    pub fn was_repaired(&self) -> bool {
        self.repaired
    }

    /// How many pages the document has.
    pub fn page_count(&self) -> usize {
        self.inner.get_pages().len()
    }

    /// The document's pages, in order.
    pub fn pages(&self) -> Vec<Page> {
        page::pages(&self.inner)
    }

    /// Every text run on one page, in the order the content stream draws them.
    ///
    /// **Draw order, not reading order.** A two-column page frequently draws
    /// its columns interleaved, and a designer may place a pull-quote
    /// anywhere at all. Ordering is [`layout`]'s job, and it needs to see
    /// every run before it can decide.
    pub fn runs(&self, page: &Page) -> Result<Vec<TextRun>, PdfError> {
        text::runs_on_page(&self.inner, page)
    }

    /// The form fields whose widgets sit on one page (spec 048, research
    /// R2). Empty for a page with none, which is most pages of most books.
    pub fn form_fields(&self, page: &Page) -> Vec<FormField> {
        form::fields_on_page(&self.inner, page.id, page.number, page.geometry.height)
    }

    /// The document's own outline, when it has one.
    ///
    /// Only about a third of real books do, which is why nothing downstream
    /// may depend on it. Useful as corroboration, never as the source of
    /// structure.
    pub fn outline(&self) -> Vec<OutlineEntry> {
        page::outline(&self.inner)
    }
}

/// One entry in a document's own table of contents.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OutlineEntry {
    pub title: String,
    pub level: u8,
    /// One-based, as a reader would count. `None` when the destination could
    /// not be resolved to a page, which happens in older documents.
    pub page: Option<u32>,
}

pub mod book;
pub mod form;
pub mod layout;
pub mod region;

pub use form::{FieldKind, FormField};
pub use region::{PageText, PositionedLine, Rect};

/// Reading a PDF in the browser — see the module for why that is safe.
#[cfg(feature = "wasm")]
pub mod wasm;
pub use repair::{absorb_object_streams, rebuild_xref};
