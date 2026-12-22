//! The System Reference Document 5.2.1, as this pack ships it (spec 126,
//! FR-036; the owner decided the whole SRD ships, O3).
//!
//! `srd-spells.json` and `srd-creatures.json` are generated from the PDF by
//! `scripts/srd/generate.mjs` and never edited by hand: a wrong value is
//! fixed in the reader or the pack's phrases, and the files regenerated.
//! Each carries the CC-BY-4.0 attribution and the SHA-256 of the PDF it was
//! read from (`docs/source_guidelines.md`).

use serde::Deserialize;
use serde_json::Value;

const SPELLS: &str = include_str!("../../srd-spells.json");
const CREATURES: &str = include_str!("../../srd-creatures.json");

/// The SHA-256 of the SRD 5.2.1 PDF both files were read from.
pub const SRD_PDF_SHA256: &str = "8974902d109d6e63672d7c490bde9ccf052410503d9cfa768237154fbc5e3d87";

/// One generated file: its attribution and its entries.
#[derive(Debug, Clone)]
pub struct SrdFile<T> {
    pub source: String,
    pub license_name: String,
    pub attribution: String,
    pub pdf_sha256: String,
    pub entries: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    source: String,
    license_name: String,
    attribution: String,
    pdf_sha256: String,
}

/// A spell as the SRD prints it, with the rules its text was read into.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SrdSpell {
    pub name: String,
    pub page: u32,
    pub casting_time: Option<String>,
    pub range: Option<String>,
    pub components: Option<String>,
    pub duration: Option<String>,
    pub text: String,
    pub rules: Option<Value>,
}

/// A creature as the SRD prints it. Traits are the manifest's ids
/// (`fire`, `poisoned`); a word the manifest does not know stays in
/// `unread_traits`, for a person to read.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SrdCreature {
    pub name: String,
    pub page: u32,
    pub armor_class: Option<String>,
    pub hit_points: Option<String>,
    pub speed: Option<String>,
    pub challenge: Option<String>,
    pub resistances: Vec<String>,
    pub vulnerabilities: Vec<String>,
    pub immunities: Vec<String>,
    pub condition_immunities: Vec<String>,
    #[serde(default)]
    pub unread_traits: Vec<String>,
    pub text: String,
    pub rules: Option<Value>,
}

fn file<T: for<'de> Deserialize<'de>>(json: &str, key: &str) -> SrdFile<T> {
    let value: Value = serde_json::from_str(json).expect("a generated SRD file parses");
    let header: Header = serde_json::from_value(value.clone()).expect("its header");
    let entries = serde_json::from_value(value[key].clone()).expect("its entries");
    SrdFile {
        source: header.source,
        license_name: header.license_name,
        attribution: header.attribution,
        pdf_sha256: header.pdf_sha256,
        entries,
    }
}

/// The SRD's spells.
pub fn spells() -> SrdFile<SrdSpell> {
    file(SPELLS, "spells")
}

/// The SRD's creatures.
pub fn creatures() -> SrdFile<SrdCreature> {
    file(CREATURES, "creatures")
}
