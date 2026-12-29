//! Spec 127 follow-up: what the raw-byte nesting scan could not see.
//!
//! The scan in `nesting.rs` reads the file as written. Three places hand
//! lopdf bytes the scan never counted: a compressed object stream's payload,
//! an object header inside a stream body that the repair path's header
//! search finds, and a cross-reference entry that points into one. Every
//! document here is built in the test.
//!
//! A test whose document overflowed the stack before the fix runs it in a
//! child process (this same test binary, re-run on the one test), on a
//! thread with the server's 8 MiB read stack: an overflow aborts the whole
//! process, so the parent survives to report it.

use std::io::Write;
use std::process::Command;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use crate::nesting_tests::{arrays, raw_pdf};
use crate::{Document, Limits, PdfError};

/// Deep enough to overflow an 8 MiB stack in lopdf's parser.
const DEEP: usize = 100_000;

/// The stack `thunderforge-server`'s sheet reads run on (`READ_STACK`).
const READ_STACK: usize = 8 * 1024 * 1024;

const CHILD: &str = "THUNDERFORGE_PDF_STACK_CHILD";

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes).expect("compress");
    encoder.finish().expect("compress")
}

/// An object stream (object 3) carrying `payload` (index included) under
/// `filter`, beside a catalog (1) and a page tree (2) of its own.
fn with_object_stream(dict_extra: &str, first: usize, body: &[u8]) -> Vec<u8> {
    let mut stream = format!(
        "<< /Type /ObjStm /N 1 /First {first} {dict_extra} /Length {} >>\nstream\n",
        body.len()
    )
    .into_bytes();
    stream.extend(body);
    stream.extend(b"\nendstream");
    raw_pdf(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
        stream,
    ])
}

/// A Flate object stream whose one object, number 4, is `object`.
fn flate_object_stream(object: &[u8]) -> Vec<u8> {
    let index = b"4 0 ".to_vec();
    let mut payload = index.clone();
    payload.extend(object);
    with_object_stream("/Filter /FlateDecode", index.len(), &zlib(&payload))
}

fn open(bytes: &[u8]) -> Result<Document, PdfError> {
    Document::from_bytes_bounded(bytes, Limits::default())
}

/// Run `build`'s document through [`open`] in a child process, on an 8 MiB
/// stack, and pass when `refused` holds for the error it returns. `name` is
/// the calling test's own name: the child re-runs exactly that test.
fn refused_in_a_child(name: &str, build: fn() -> Vec<u8>, refused: fn(&PdfError) -> bool) {
    if std::env::var(CHILD).as_deref() == Ok(name) {
        let verdict = std::thread::Builder::new()
            .stack_size(READ_STACK)
            .spawn(move || match open(&build()) {
                Ok(_) => Err("the document opened".to_string()),
                Err(error) if refused(&error) => Ok(error.to_string()),
                Err(error) => Err(format!("refused, but as: {error}")),
            })
            .expect("spawn")
            .join()
            .unwrap_or_else(|_| Err("the read panicked".into()));
        eprintln!("child verdict: {verdict:?}");
        #[allow(clippy::exit)]
        std::process::exit(if verdict.is_ok() { 0 } else { 1 });
    }
    let module = module_path!()
        .split_once("::")
        .map_or(module_path!(), |(_, rest)| rest);
    let test = format!("{module}::{name}");
    let output = Command::new(std::env::current_exe().expect("test binary"))
        .args([test.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, name)
        .output()
        .expect("run the child");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let tail: String = stderr
        .lines()
        .filter(|line| line.contains("verdict") || line.contains("overflow"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        output.status.success(),
        "{test}: the child did not refuse cleanly ({}): {tail}",
        output.status
    );
}

fn too_deep(error: &PdfError) -> bool {
    matches!(error, PdfError::TooDeeplyNested)
}

#[test]
fn a_hundred_thousand_arrays_in_a_flate_object_stream_are_refused() {
    refused_in_a_child(
        "a_hundred_thousand_arrays_in_a_flate_object_stream_are_refused",
        || flate_object_stream(&arrays(DEEP)),
        too_deep,
    );
}

#[test]
fn an_index_offset_into_a_string_of_the_payload_is_scanned_from_there() {
    // Read from the start, the payload is one string; lopdf reads object 4
    // from the offset the index gives, which is inside it.
    refused_in_a_child(
        "an_index_offset_into_a_string_of_the_payload_is_scanned_from_there",
        || {
            let index = b"4 1 ".to_vec();
            let mut payload = index.clone();
            payload.push(b'(');
            payload.extend(arrays(DEEP));
            payload.push(b')');
            with_object_stream("/Filter /FlateDecode", index.len(), &zlib(&payload))
        },
        too_deep,
    );
}

/// A stream (object 3) whose body is an object header and deep arrays:
/// skipped by its `/Length`, so the file scan never counts them.
fn hidden_in_a_stream_body() -> (Vec<u8>, Vec<u8>) {
    let mut body = b"\n4 0 obj\n".to_vec();
    body.extend(arrays(DEEP));
    body.extend(b"\nendobj\n");
    let mut stream = format!("<< /Length {} >>\nstream\n", body.len()).into_bytes();
    stream.extend(&body);
    stream.extend(b"\nendstream");
    (stream, body)
}

#[test]
fn an_object_hidden_in_a_stream_body_is_refused_on_the_repair_path() {
    // No cross-reference table at all: lopdf refuses it, the repair path
    // looks for `N G obj` at line starts, and one is in the body.
    refused_in_a_child(
        "an_object_hidden_in_a_stream_body_is_refused_on_the_repair_path",
        || {
            let (stream, _) = hidden_in_a_stream_body();
            let mut bytes = b"%PDF-1.4\n".to_vec();
            for (id, body) in [
                b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
                b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
                stream,
            ]
            .iter()
            .enumerate()
            {
                bytes.extend(format!("{} 0 obj\n", id + 1).bytes());
                bytes.extend(body);
                bytes.extend(b"\nendobj\n");
            }
            bytes
        },
        too_deep,
    );
}

#[test]
fn an_object_hidden_in_a_stream_body_is_refused_when_the_xref_points_at_it() {
    refused_in_a_child(
        "an_object_hidden_in_a_stream_body_is_refused_when_the_xref_points_at_it",
        || {
            let (stream, _) = hidden_in_a_stream_body();
            let mut bytes = raw_pdf(&[
                b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
                b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
                stream,
            ]);
            // An incremental update whose table says object 4 lives at the
            // header inside the stream body.
            let at = bytes
                .windows(7)
                .position(|w| w == b"4 0 obj")
                .expect("the hidden header");
            let previous = bytes
                .windows(9)
                .rposition(|w| w == b"startxref")
                .expect("startxref");
            let previous_xref: usize = String::from_utf8_lossy(&bytes[previous + 10..])
                .split_whitespace()
                .next()
                .and_then(|n| n.parse().ok())
                .expect("offset");
            let xref = bytes.len();
            bytes.extend(
                format!(
                    "xref\n4 1\n{at:010} 00000 n \ntrailer\n<< /Size 5 /Root 1 0 R /Prev {previous_xref} >>\nstartxref\n{xref}\n%%EOF\n"
                )
                .bytes(),
            );
            bytes
        },
        too_deep,
    );
}

#[test]
fn an_inflate_bomb_in_an_object_stream_is_refused() {
    // 32 MiB of spaces deflate to a few tens of kilobytes.
    let index = b"4 0 ".to_vec();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&index).unwrap();
    let spaces = vec![b' '; 1024 * 1024];
    for _ in 0..32 {
        encoder.write_all(&spaces).unwrap();
    }
    encoder.write_all(b"1").unwrap();
    let compressed = encoder.finish().unwrap();
    assert!(compressed.len() < 256 * 1024, "{}", compressed.len());
    let bytes = with_object_stream("/Filter /FlateDecode", index.len(), &compressed);
    match open(&bytes) {
        Err(PdfError::TooLarge { limit, .. }) => {
            assert_eq!(limit, Limits::default().max_bytes)
        }
        Err(other) => panic!("expected a size refusal, got {other}"),
        Ok(_) => panic!("expected a size refusal, the document opened"),
    }
}

#[test]
fn more_object_streams_than_the_cap_are_refused() {
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
    ];
    let max = crate::object_streams::MAX_OBJECT_STREAMS;
    for n in 0..=max {
        let payload = format!("{} 0 1", 10_000 + n);
        let body = zlib(payload.as_bytes());
        let mut stream = format!(
            "<< /Type /ObjStm /N 1 /First 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            body.len()
        )
        .into_bytes();
        stream.extend(body);
        stream.extend(b"\nendstream");
        objects.push(stream);
    }
    assert!(matches!(
        open(&raw_pdf(&objects)),
        Err(PdfError::Unreadable(_))
    ));
}

#[test]
fn an_object_stream_under_a_filter_the_scan_does_not_decode_is_refused() {
    // lopdf would decode each of these itself, out of the scan's sight.
    let lzw = with_object_stream("/Filter /LZWDecode", 4, b"\x80\x0b\x60\x50\x22");
    assert!(matches!(open(&lzw), Err(PdfError::Unreadable(_))));
    let predicted = with_object_stream(
        "/Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 4 >>",
        4,
        &zlib(b"4 0 1"),
    );
    assert!(matches!(open(&predicted), Err(PdfError::Unreadable(_))));
    for encoding in [
        "/Filter /BrotliDecode",
        "/Filter /RunLengthDecode",
        "/Filter /ASCIIHexDecode",
        "/Filter [/ASCII85Decode /FlateDecode]",
        "/Filter /Fl /DecodeParms << /Predictor 2 >>",
        "/F#69lter /LZWDecode",
    ] {
        let bytes = with_object_stream(encoding, 4, &zlib(b"4 0 1"));
        assert!(
            matches!(open(&bytes), Err(PdfError::Unreadable(_))),
            "{encoding}"
        );
    }
}

/// Zlib data for an object stream of one number and `mib` MiB of spaces.
fn bomb(mib: usize) -> Vec<u8> {
    let mut payload = b"4 0 1".to_vec();
    payload.resize(mib * 1024 * 1024, b' ');
    zlib(&payload)
}

fn assert_too_large(bytes: &[u8]) {
    match open(bytes) {
        Err(PdfError::TooLarge { .. }) => {}
        Err(other) => panic!("expected a size refusal, got {other}"),
        Ok(_) => panic!("expected a size refusal, the document opened"),
    }
}

/// A Flate stream object with `keys` in its dictionary.
fn stream_object(keys: &str, body: &[u8]) -> Vec<u8> {
    let mut stream = format!(
        "<< {keys} /Filter /FlateDecode /Length {} >>\nstream\n",
        body.len()
    )
    .into_bytes();
    stream.extend(body);
    stream.extend(b"\nendstream");
    stream
}

fn catalog_and_pages() -> Vec<Vec<u8>> {
    vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
    ]
}

#[test]
fn an_object_stream_that_does_not_say_it_is_one_is_still_bounded() {
    // lopdf expands whatever container the cross-reference table names, to
    // resolve an indirect `/Length`, without asking for its `/Type`.
    for keys in [
        "/N 1 /First 4",
        "/N 1 /F#69rst 4",
        "/Type /Other /N 1 /First 4",
    ] {
        let mut objects = catalog_and_pages();
        objects.push(stream_object(keys, &bomb(32)));
        assert_too_large(&raw_pdf(&objects));
    }
}

#[test]
fn object_streams_share_one_budget() {
    // Each is inside the limit on its own; together they are not.
    let mut objects = catalog_and_pages();
    for _ in 0..3 {
        objects.push(stream_object("/Type /ObjStm /N 1 /First 4", &bomb(4)));
    }
    assert_too_large(&raw_pdf(&objects));
}

#[test]
fn an_object_stream_no_table_names_is_still_bounded() {
    // Inside another stream's body, where only a rebuild of the table by
    // scanning for headers would find it, and with no table to begin with.
    let mut hidden = b"\n9 0 obj\n".to_vec();
    hidden.extend(stream_object("/Type /ObjStm /N 1 /First 4", &bomb(32)));
    hidden.extend(b"\nendobj\n");
    let mut outer = format!("<< /Length {} >>\nstream\n", hidden.len()).into_bytes();
    outer.extend(hidden);
    outer.extend(b"\nendstream");
    let mut objects = catalog_and_pages();
    objects.push(outer);
    let whole = raw_pdf(&objects);
    assert_too_large(&whole);
    let table = whole
        .windows(5)
        .rposition(|w| w == b"\nxref")
        .expect("a table");
    assert_too_large(&whole[..table]);
}

#[test]
fn a_length_that_lies_does_not_hide_a_bomb() {
    let body = bomb(32);
    let mut stream =
        b"<< /Type /ObjStm /N 1 /First 4 /Filter /FlateDecode /Length 3 >>\nstream\n".to_vec();
    stream.extend(body);
    stream.extend(b"\nendstream");
    let mut objects = catalog_and_pages();
    objects.push(stream);
    assert_too_large(&raw_pdf(&objects));
}

#[test]
fn an_encrypted_document_is_refused_before_it_is_read() {
    let mut objects = catalog_and_pages();
    objects.push(b"<< /Filter /Standard /V 1 /R 2 >>".to_vec());
    let bytes = raw_pdf(&objects);
    let text = String::from_utf8(bytes).expect("ascii");
    let encrypted = text.replace("trailer\n<<", "trailer\n<< /Encrypt 3 0 R");
    assert_ne!(text, encrypted);
    assert!(matches!(
        open(encrypted.as_bytes()),
        Err(PdfError::Encrypted)
    ));
}

#[test]
fn hostile_index_numbers_do_not_panic_the_repair_path() {
    // No table, so our own repair and its reading of object streams run.
    let huge = usize::MAX;
    for keys in [
        format!("/Type /ObjStm /N {} /First 24", i64::MAX),
        "/Type /ObjStm /N 1 /First 24".to_string(),
    ] {
        let payload = format!("4 {huge:020}  1");
        let mut objects = catalog_and_pages();
        objects.push(stream_object(&keys, &zlib(payload.as_bytes())));
        let whole = raw_pdf(&objects);
        let table = whole
            .windows(5)
            .rposition(|w| w == b"\nxref")
            .expect("a table");
        let _ = open(&whole[..table]);
        let stream = lopdf::Stream::new(
            lopdf::dictionary! { "Type" => "ObjStm", "N" => i64::MAX, "First" => 23 },
            payload.into_bytes(),
        );
        let mut document = lopdf::Document::new();
        document.objects.insert((3, 0), stream.into());
        crate::repair::absorb_object_streams(&mut document);
    }
}

#[test]
fn an_ordinary_object_stream_still_opens() {
    // The page tree and its one page live compressed in the stream, as
    // PDF 1.5 writers put them.
    let objects = [
        "<< /Type /Pages /Kids [5 0 R] /Count 1 /MediaBox [0 0 612 792] >>",
        "<< /Type /Page /Parent 4 0 R /Resources << >> >>",
    ];
    let first_object = objects[0].len() + 1;
    let index = format!("4 0 5 {first_object} ");
    let mut payload = index.clone().into_bytes();
    payload.extend(objects.join(" ").bytes());
    let mut stream = format!(
        "<< /Type /ObjStm /N 2 /First {} /Filter /FlateDecode /Length {} >>\nstream\n",
        index.len(),
        zlib(&payload).len()
    )
    .into_bytes();
    stream.extend(zlib(&payload));
    stream.extend(b"\nendstream");
    let bytes = raw_pdf(&[
        b"<< /Type /Catalog /Pages 4 0 R >>".to_vec(),
        b"<< /Producer (test) >>".to_vec(),
        stream,
    ]);
    let document = open(&bytes).expect("opens");
    assert_eq!(document.page_count(), 1);
}
