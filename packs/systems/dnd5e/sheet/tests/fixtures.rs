//! The generated fixtures (spec 048 T024).
//!
//! Each fixture is generated from `fixtures/characters.rs` on the measured
//! layout, and its sha256 is pinned here, so a change to the generator or a
//! character is a visible diff. Regenerate the committed files with
//! `THUNDERFORGE_WRITE_FIXTURES=1 cargo test -p thunderforge-system-dnd5e-sheet --test fixtures`,
//! then update the pins.

#[path = "fixtures/characters.rs"]
mod characters;
#[path = "fixtures/gen.rs"]
mod generator;
#[allow(dead_code)]
#[path = "fixtures/party.rs"]
mod party;
#[allow(dead_code)]
#[path = "fixtures/wizard11.rs"]
mod wizard11;

use std::path::PathBuf;

use sha2::{Digest, Sha256};
use thunderforge_pdf::Document;

const PINNED: &[(&str, &str)] = &[
    (
        "fighter-5.pdf",
        "8103d3d825ebb74ddad194463981842eb94302f0a4d93cd047c9320679f729f3",
    ),
    (
        "fighter3-wizard2.pdf",
        "2846a0ccc9eb3e9620cc1bc28774e99ddaf366c1f916d53124ad9f5fb76c1130",
    ),
    (
        "fighter3-wizard2-l6.pdf",
        "5a23bd01e4edef9f9da2eb9c84b8c99ca60623254ce4836fe00c57fb11f6a3ea",
    ),
    (
        "cleric-7.pdf",
        "ea18baa03988165090668c2d4177c3b46f5dbc687ca13b3b2d1459ddd6376334",
    ),
    (
        "rogue-4.pdf",
        "c7e97198bc72acc1fb8db352b3105f780bed945b4daaecb5e1d6c5cda930ed02",
    ),
    (
        "warforged-defences.pdf",
        "14dee24cea47af2a9945d6ea1a2758364b52a3c50f4a4993637d507d06599d5e",
    ),
    (
        "uncertain-mark.pdf",
        "d3a273a052efbe1356891145b9b0a14a960963fa3d912b573121761eb5044799",
    ),
    (
        "review-checks.pdf",
        "01ea85cb1d3a37e0dd322c9960a49c78762a7a143861e81e59b4c6287215d634",
    ),
    (
        "wizard11-cleric1.pdf",
        "65423881f8c21c62440f467503242ab196de74be4b23c3073f0941bc7edf17c9",
    ),
    (
        "barbarian12.pdf",
        "576a38d8ab69f0cbf70cd4be19f3ca0fa498af1f4e884f1715cc55c7a3791bf7",
    ),
    (
        "barbarian12-twin.pdf",
        "e3380ddb43d44807417c7ab2574b47e0d516247f439f9f49cc3982348696c637",
    ),
    (
        "not-a-ddb-sheet.pdf",
        "152644fa46dc82ae719f7f6b81bbd0221ec584f3ee58b62c9b7488048b903144",
    ),
    (
        "password-protected.pdf",
        "ab87eaacc369f622d22585b95dd205768083fe8df4ac1a7930b2085fb2e5a63c",
    ),
    (
        "too-many-pages.pdf",
        "16c14f1f32bc93d320653bafa53ceb7a763427e7c90bbf6e2d808d4f5f91a51f",
    ),
];

fn generated() -> Vec<(&'static str, Vec<u8>)> {
    let mut out: Vec<(&'static str, Vec<u8>)> = characters::all()
        .iter()
        .map(|c| (c.file, generator::sheet(c)))
        .collect();
    out.push(("not-a-ddb-sheet.pdf", generator::not_a_sheet()));
    out.push(("password-protected.pdf", generator::password_protected()));
    out.push(("too-many-pages.pdf", generator::too_many_pages()));
    out
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn generation_is_deterministic() {
    assert!(generated() == generated(), "two runs wrote different bytes");
}

#[test]
fn the_committed_fixtures_are_the_generated_ones() {
    let fixtures = generated();
    if std::env::var_os("THUNDERFORGE_WRITE_FIXTURES").is_some() {
        for (file, bytes) in &fixtures {
            std::fs::write(dir().join(file), bytes).expect("write fixture");
        }
    }
    let table: Vec<String> = fixtures
        .iter()
        .map(|(file, bytes)| format!("    (\"{file}\", \"{}\"),", sha256(bytes)))
        .collect();
    for (file, bytes) in &fixtures {
        let pinned = PINNED.iter().find(|(name, _)| name == file);
        assert_eq!(
            pinned.map(|(_, hash)| *hash),
            Some(sha256(bytes).as_str()),
            "{file}: the pin does not match; the generated table is\n{}",
            table.join("\n")
        );
        let committed = std::fs::read(dir().join(file)).expect("committed fixture");
        assert!(
            &committed == bytes,
            "{file}: the committed file is not the generated one"
        );
    }
    assert_eq!(PINNED.len(), fixtures.len(), "a pin names no fixture");
}

/// The fixtures read back through the reader's own PDF layer: the values
/// sit in widget fields on the pages a real export puts them on.
#[test]
fn the_fixtures_read_back() {
    for character in characters::all() {
        let bytes = generator::sheet(&character);
        let doc = Document::from_bytes(&bytes).expect("parses");
        let expected = generator::all_values(&character);
        let pages = doc.pages();
        let want_pages =
            3 + usize::from(character.features.len() > 3) + usize::from(character.spells.is_some());
        assert_eq!(pages.len(), want_pages, "{}", character.file);
        let mut read = std::collections::BTreeMap::new();
        for page in &pages {
            for field in doc.form_fields(page) {
                if !field.value.is_empty() {
                    read.insert(field.name, field.value);
                }
            }
        }
        for (name, value) in &read {
            assert_eq!(
                expected.get(name),
                Some(value),
                "{}: {name:?} read back differently",
                character.file
            );
        }
        assert_eq!(read["CharacterName"], character.name, "{}", character.file);
    }
    let other = Document::from_bytes(&generator::not_a_sheet()).expect("parses");
    assert_eq!(other.page_count(), 1);
    assert!(other.form_fields(&other.pages()[0]).is_empty());
}
