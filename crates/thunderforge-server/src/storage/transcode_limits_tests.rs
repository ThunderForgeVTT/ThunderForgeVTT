//! Spec 127 (US4, T041): every image decode in `transcode` runs under explicit
//! limits, 16 384 px per side and a decoded-allocation cap, and says so in
//! the upload's own error.

use image::{DynamicImage, ExtendedColorType, ImageEncoder};

use super::transcode::{
    transcode_map_background, transcode_scene_preview, transcode_to_lore_renditions,
    transcode_to_webp,
};

const REFUSAL: &str =
    "This image is too large to process (max 16384 px per side, 256 MiB decoded).";

/// CRC-32 (IEEE), as PNG chunks carry it.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// A well-formed PNG whose header claims `width` x `height` RGBA pixels and
/// whose data is an empty zlib stream: a few dozen bytes on the wire.
fn png_claiming(width: u32, height: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
    chunk(&mut out, b"IHDR", &ihdr);
    // zlib header, one empty stored final block, Adler-32 of nothing.
    chunk(
        &mut out,
        b"IDAT",
        &[
            0x78, 0x01, 0x01, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x01,
        ],
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A real, fully encoded PNG of the given size.
fn png_of(width: u32, height: u32) -> Vec<u8> {
    let img = DynamicImage::new_rgba8(width, height);
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(img.as_bytes(), width, height, ExtendedColorType::Rgba8)
        .expect("encode png");
    bytes
}

/// Every decode entry point refuses `bytes` with the limits' message.
fn refused_everywhere(bytes: &[u8]) {
    let messages = [
        transcode_to_webp(bytes).map(|_| ()),
        transcode_map_background(bytes, 128.0).map(|_| ()),
        transcode_scene_preview(bytes).map(|_| ()),
        transcode_to_lore_renditions(bytes).map(|_| ()),
    ]
    .map(|r| r.map_err(|e| e.to_string()));
    for (path, result) in ["canvas", "map background", "scene preview", "lore"]
        .iter()
        .zip(messages)
    {
        assert_eq!(result, Err(REFUSAL.to_owned()), "{path} decode");
    }
}

#[test]
fn a_tiny_png_claiming_ten_gigapixels_is_refused_before_decoding() {
    let bytes = png_claiming(100_000, 100_000);
    assert!(bytes.len() < 512, "the attack is {} bytes", bytes.len());
    let started = std::time::Instant::now();
    refused_everywhere(&bytes);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "refused from the header, not by decoding"
    );
}

#[test]
fn a_side_over_16384_px_is_refused_by_dimension() {
    // 800 KB decoded: well inside the allocation cap, refused for its width.
    refused_everywhere(&png_of(20_000, 10));
}

#[test]
fn the_largest_example_map_is_accepted() {
    use base64::Engine as _;

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/maps/little-fish-academy.dd2vtt");
    let file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("read fixture")).expect("json");
    let image = base64::engine::general_purpose::STANDARD
        .decode(file["image"].as_str().expect("image field"))
        .expect("base64");
    let decoded = image::load_from_memory(&image).expect("fixture decodes");
    assert_eq!((decoded.width(), decoded.height()), (6144, 3456));

    let background = transcode_map_background(&image, 128.0).expect("accepted");
    assert!(background.image.width <= 4096 && background.image.height <= 4096);
}
