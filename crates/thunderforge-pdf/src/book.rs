//! A book read into a system's declared content: the lines of some pages in
//! reading order, then the entries every pattern finds in them.
//!
//! The browser's `read_content` and the SRD generator
//! (`examples/read_book.rs`, spec 126 T067) both read through here, so a
//! book reads the same wherever it is read.

use thunderforge_canvas_core::content_patterns::{ContentPatterns, Shape};
use thunderforge_content::{Entry, SourceLine};

use crate::{Document, layout};

/// The lines of `count` pages from page number `from`, in reading order,
/// and how many of those pages yielded no text.
///
/// Selected by page *number*, exactly as `read_pdf` does. Skipping by index
/// instead would disagree with it on any document whose page numbering does
/// not start at one.
pub fn source_lines(document: &Document, from: u32, count: u32) -> (Vec<SourceLine>, usize) {
    let mut lines: Vec<SourceLine> = Vec::new();
    let mut silent_pages = 0usize;
    for page in document
        .pages()
        .iter()
        .filter(|page| page.number >= from.max(1))
        .take(count as usize)
    {
        let Ok(runs) = document.runs(page) else {
            silent_pages += 1;
            continue;
        };
        let assembled = layout::lines(&runs);
        if assembled.is_empty() {
            silent_pages += 1;
            continue;
        }
        let body = layout::body_size(&assembled);
        for line in layout::reading_order(assembled, page.geometry) {
            if line.text.trim().is_empty() {
                continue;
            }
            let suspect =
                layout::looks_letter_spaced(&line.text) || layout::looks_unreadable(&line.text);
            let heading = layout::is_heading(&line, body);
            lines.push(SourceLine {
                text: line.text,
                size: line.size,
                bold: line.bold,
                page: page.number,
                suspect,
                heading,
            });
        }
    }
    (lines, silent_pages)
}

/// Every entry each declared pattern finds in `lines`.
pub fn entries(lines: &[SourceLine], declared: &ContentPatterns) -> Vec<Entry> {
    let mut out = Vec::new();
    for pattern in &declared.patterns {
        out.extend(match pattern.shape {
            Shape::Anchored => thunderforge_content::anchored::entries(lines, pattern),
            Shape::Prose => thunderforge_content::prose::entries(lines, pattern),
        });
    }
    out
}
