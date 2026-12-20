//! The D&D Beyond character sheet reader (spec 048).
//!
//! D&D Beyond exports keep every value in a widget form field (`/V`) and draw
//! only the labels, so the reader finds the sheet by its labels and reads
//! each value by its field's name. The field names were measured from real
//! exports (`tests/fixtures/ddb-layout.json`).
//!
//! The reader is pure: the same bytes give the same reading in the browser
//! (as wasm) and on the server, which is what lets the two agree on a plan.

mod browser;
mod content;
mod fields;
mod glyphs;
mod recognise;
mod text;
#[cfg(feature = "wasm")]
mod wasm;

use thunderforge_pdf::Document;
use thunderforge_sheet_import::{
    Field, ImportedCharacter, ReadError, ReaderStamp, Recognition, SheetReader, Source,
};

pub use browser::read_sheet_json;
pub use recognise::NOT_A_SHEET;

/// The `ddb-pdf` reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct DdbPdf;

/// Bumped whenever the same bytes could read differently.
pub const VERSION: &str = "3";

impl SheetReader for DdbPdf {
    fn id(&self) -> &'static str {
        "ddb-pdf"
    }

    fn version(&self) -> &'static str {
        VERSION
    }

    fn recognise(&self, doc: &Document) -> Recognition {
        recognise::recognise(doc)
    }

    fn read(&self, doc: &Document) -> Result<ImportedCharacter, ReadError> {
        if let Recognition::No { reason } = recognise::recognise(doc) {
            return Err(ReadError::NotRecognised(reason));
        }
        let sheet = fields::Sheet::read(doc);
        let mut character = fields::read_character(&sheet)?;
        character.content = content::read_content(&sheet, &character);
        subclasses(&mut character);
        character.reader = ReaderStamp {
            id: self.id().to_string(),
            version: self.version().to_string(),
        };
        Ok(character)
    }
}

/// The export prints a subclass only as the choice under the class's
/// "<Class> Subclass" feature (spec 119 FR-001): that choice is the class's
/// subclass. A class with no such choice keeps its subclass unread.
fn subclasses(character: &mut ImportedCharacter) {
    for feature in character.content.iter().filter(|c| c.kind == "feature") {
        let (Some(name), Some(choice)) = (feature.name.value.as_deref(), &feature.link.choice)
        else {
            continue;
        };
        let Some(class) = name
            .strip_suffix(" Subclass")
            .or_else(|| name.strip_suffix(" subclass"))
        else {
            continue;
        };
        if !feature
            .link
            .granted_by
            .iter()
            .any(|by| by.eq_ignore_ascii_case(class))
        {
            continue;
        }
        let source = feature.name.source.clone().map(|s| Source {
            text: choice.clone(),
            ..s
        });
        if let Some(entry) = character.classes.iter_mut().find(|k| {
            k.name
                .value
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(class))
        }) {
            entry.subclass = Field::read(choice.clone(), source);
        }
    }
}
