//! Spec 127 T038: a hostile document's nesting costs a refusal, never the
//! stack.
//!
//! lopdf's parser recurses once per `[` or `<<`, and so did two walks of our
//! own: a form value's array (which also followed references round a cycle
//! forever) and a content-stream operand. Each test here builds its document
//! in the test, deep enough that an unbounded walk overflows a test thread's
//! stack.

use std::time::{Duration, Instant};

use lopdf::{Object, Stream, dictionary};

use crate::content::{Operand, operand_of};
use crate::{Document, Limits, MAX_NESTING, PdfError};

const DEEP: usize = 10_000;

const ANY_SIZE: Limits = Limits {
    max_bytes: usize::MAX,
    max_pages: u32::MAX,
};

/// A PDF written by hand, so that it can hold what lopdf's writer would
/// itself recurse on. `objects[0]` is object 1, the catalog.
pub(crate) fn raw_pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

/// A catalog carrying `extra`, and an empty page tree.
fn catalog_with(extra: &[u8]) -> Vec<u8> {
    let mut catalog = b"<< /Type /Catalog /Pages 2 0 R /Extra ".to_vec();
    catalog.extend(extra);
    catalog.extend(b" >>");
    raw_pdf(&[catalog, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec()])
}

pub(crate) fn arrays(depth: usize) -> Vec<u8> {
    let mut out = vec![b'['; depth];
    out.extend(vec![b']'; depth]);
    out
}

fn is_too_deep(result: Result<Document, PdfError>) -> bool {
    matches!(result, Err(PdfError::TooDeeplyNested))
}

#[test]
fn ten_thousand_nested_arrays_are_refused_before_parsing_and_fast() {
    let bytes = catalog_with(&arrays(DEEP));
    let started = Instant::now();
    let result = Document::from_bytes_bounded(&bytes, ANY_SIZE);
    let took = started.elapsed();
    match result {
        Err(error @ PdfError::TooDeeplyNested) => assert_eq!(
            error.to_string(),
            "This PDF nests deeper than 64 levels and can't be read."
        ),
        Err(other) => panic!("expected a nesting refusal, got {other}"),
        Ok(_) => panic!("expected a nesting refusal, the document opened"),
    }
    assert!(took < Duration::from_secs(1), "took {took:?}");
}

#[test]
fn ten_thousand_nested_dictionaries_are_refused() {
    let mut deep = b"<< /A ".repeat(DEEP);
    deep.extend(b"1");
    deep.extend(b" >>".repeat(DEEP));
    assert!(is_too_deep(Document::from_bytes_bounded(
        &catalog_with(&deep),
        ANY_SIZE
    )));
}

#[test]
fn the_cap_is_sixty_four_levels_counting_the_catalog() {
    // The catalog's own `<<` is one level.
    let at_cap = catalog_with(&arrays(MAX_NESTING - 1));
    let over = catalog_with(&arrays(MAX_NESTING));
    assert!(!is_too_deep(Document::from_bytes_bounded(
        &at_cap, ANY_SIZE
    )));
    assert!(is_too_deep(Document::from_bytes_bounded(&over, ANY_SIZE)));
}

#[test]
fn brackets_in_strings_comments_and_stream_bodies_do_not_count() {
    let deep_text = "[".repeat(DEEP);
    // A literal string with escaped and balanced parens round the brackets,
    // a hex string, and a comment.
    let extra =
        format!("(a \\( b ( {deep_text} ) \\) c {deep_text}) <5B5B5B> % {deep_text}\n /Next 1");
    let body = arrays(DEEP);
    // A stream whose /Length is direct, and one whose /Length is a
    // reference, so the scan has to find `endstream` itself.
    let mut direct = format!("<< /Length {} >>\nstream\n", body.len()).into_bytes();
    direct.extend(&body);
    direct.extend(b"\nendstream");
    let mut indirect = b"<< /Length 5 0 R >>\nstream\n".to_vec();
    indirect.extend(&body);
    indirect.extend(b"\nendstream");
    let mut catalog = b"<< /Type /Catalog /Pages 2 0 R /Extra ".to_vec();
    catalog.extend(extra.as_bytes());
    catalog.extend(b" /S1 3 0 R /S2 4 0 R >>");
    let bytes = raw_pdf(&[
        catalog,
        b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
        direct,
        indirect,
        body.len().to_string().into_bytes(),
    ]);
    assert!(!crate::nesting_exceeds(&bytes, MAX_NESTING));
}

#[test]
fn every_real_sheet_fixture_passes_the_scan() {
    let systems = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems");
    let mut seen = 0;
    for system in std::fs::read_dir(systems).expect("packs/systems") {
        let fixtures = system.unwrap().path().join("sheet/tests/fixtures");
        let Ok(entries) = std::fs::read_dir(&fixtures) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("pdf") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !crate::nesting_exceeds(&bytes, MAX_NESTING),
                "{} refused by the nesting scan",
                path.display()
            );
            assert!(
                !is_too_deep(Document::from_bytes_bounded(&bytes, ANY_SIZE)),
                "{} refused as too deep",
                path.display()
            );
            seen += 1;
        }
    }
    assert!(seen >= 18, "only {seen} fixtures found");
}

/// One page with one widget whose `/V` is whatever `value` builds.
fn form_with_value(value: impl FnOnce(&mut lopdf::Document) -> Object) -> Vec<u8> {
    let mut doc = lopdf::Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let page_id = doc.new_object_id();
    let value = value(&mut doc);
    let widget_id = doc.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Widget",
        "T" => Object::string_literal("Cycle"),
        "FT" => "Tx",
        "V" => value,
        "Rect" => vec![10.into(), 10.into(), 50.into(), 30.into()],
        "P" => page_id,
    });
    let content_id = doc.add_object(Stream::new(dictionary! {}, Vec::new()));
    doc.objects.insert(
        page_id,
        Object::Dictionary(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Annots" => vec![widget_id.into()],
        }),
    );
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("save");
    bytes
}

fn fields_of(bytes: &[u8]) -> Vec<crate::FormField> {
    let doc = Document::from_bytes_bounded(bytes, ANY_SIZE).expect("opens");
    doc.pages()
        .iter()
        .flat_map(|page| doc.form_fields(page))
        .collect()
}

#[test]
fn a_form_value_that_refers_to_itself_terminates() {
    // `5 0 obj [5 0 R]`: the array's only item is the array.
    let bytes = form_with_value(|doc| {
        let id = doc.new_object_id();
        doc.objects
            .insert(id, Object::Array(vec![Object::Reference(id)]));
        Object::Reference(id)
    });
    let fields = fields_of(&bytes);
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].name, "Cycle");
}

#[test]
fn a_form_value_chained_through_ten_thousand_references_is_bounded() {
    // Each object is `[next 0 R]`: no cycle, but deep, and each level is a
    // separate object so the file itself nests one level at a time.
    let bytes = form_with_value(|doc| {
        let ids: Vec<_> = (0..DEEP).map(|_| doc.new_object_id()).collect();
        for pair in ids.windows(2) {
            doc.objects
                .insert(pair[0], Object::Array(vec![Object::Reference(pair[1])]));
        }
        doc.objects
            .insert(*ids.last().unwrap(), Object::string_literal("bottom"));
        Object::Reference(ids[0])
    });
    assert!(!crate::nesting_exceeds(&bytes, MAX_NESTING));
    assert_eq!(fields_of(&bytes).len(), 1);
}

/// An array nested `depth` deep, built without recursion. Hand it to
/// [`unnest`] when done: dropping it whole would recurse too.
fn nested_object(depth: usize) -> Object {
    let mut object = Object::Integer(1);
    for _ in 0..depth {
        object = Object::Array(vec![object]);
    }
    object
}

/// Drop a deep array one level at a time.
fn unnest(mut object: Object) {
    while let Object::Array(mut items) = object {
        object = items.pop().unwrap_or(Object::Null);
    }
}

#[test]
fn form_text_of_caps_its_depth() {
    let deep = nested_object(DEEP);
    let doc = lopdf::Document::with_version("1.5");
    let text = crate::form::text_of(&doc, &deep);
    unnest(deep);
    // Too deep to read is read as nothing; the point is that it returns.
    assert!(text.is_empty(), "{text:?}");
}

fn operand_depth(operand: &Operand) -> usize {
    let mut depth = 0;
    let mut at = operand;
    while let Operand::Array(items) = at {
        depth += 1;
        match items.first() {
            Some(next) => at = next,
            None => break,
        }
    }
    depth
}

#[test]
fn a_content_operand_nested_ten_thousand_deep_is_bounded() {
    let deep = nested_object(DEEP);
    let operand = operand_of(&deep);
    unnest(deep);
    assert!(operand_depth(&operand) <= 32, "{}", operand_depth(&operand));
}

#[test]
fn a_page_whose_content_nests_ten_thousand_arrays_reads_as_nothing() {
    let mut content = arrays(DEEP);
    content.extend(b" TJ\n");
    let mut doc = lopdf::Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let content_id = doc.add_object(Stream::new(dictionary! {}, content));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("save");

    // The stream body is skipped by the file scan, so the file opens …
    let document = Document::from_bytes_bounded(&bytes, ANY_SIZE).expect("opens");
    let page = &document.pages()[0];
    // … and the page's own content is held to the same cap before lopdf
    // tokenises it.
    assert!(crate::content::operations(&document.inner, page.id).is_empty());
    assert!(
        document
            .runs(page)
            .map(|runs| runs.is_empty())
            .unwrap_or(true)
    );
}
