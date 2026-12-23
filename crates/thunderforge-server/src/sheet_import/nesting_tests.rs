//! Spec 127 (T039): a PDF that nests 10 000 levels deep is refused as a
//! sheet that can't be read, counted as `refusals{nesting}`, and the next
//! import reads as before. Every server read (the upload path and the
//! D&D Beyond worker) goes through `read_off_runtime`.

use super::apply::read_off_runtime;
use crate::resilience::refusal::{RefusalReason, refusal_count};

const FIGHTER: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/fighter-5.pdf");

/// A catalog carrying an array nested `depth` deep, written by hand so that
/// no writer recurses on it first.
fn nested_pdf(depth: usize) -> Vec<u8> {
    let mut catalog = b"<< /Type /Catalog /Pages 2 0 R /Extra ".to_vec();
    catalog.extend(vec![b'['; depth]);
    catalog.extend(vec![b']'; depth]);
    catalog.extend(b" >>");
    let objects = [catalog, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec()];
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

#[tokio::test]
async fn a_ten_thousand_deep_pdf_is_refused_counted_and_the_next_import_reads() {
    let before = refusal_count(RefusalReason::Nesting);

    let error = read_off_runtime("dnd5e".into(), nested_pdf(10_000))
        .await
        .expect_err("a 10 000-deep PDF is refused");
    assert_eq!(error.code(), "SHEET_UNREADABLE", "{error}");
    assert_eq!(
        error.message(),
        "This PDF nests deeper than 64 levels and can't be read."
    );
    assert!(
        refusal_count(RefusalReason::Nesting) > before,
        "the refusal is counted as refusals{{nesting}}"
    );

    let (reading, _) = read_off_runtime("dnd5e".into(), FIGHTER.to_vec())
        .await
        .expect("an ordinary sheet still reads");
    assert!(!reading.reader.id.is_empty());
}
