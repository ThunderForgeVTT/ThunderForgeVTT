//! Reading a sheet: the system's readers, run off the async runtime on a
//! stack of their own (spec 127, T044).

use serde_json::Value;
use thunderforge_canvas_core::system_contribution::contribution_for;
use thunderforge_sheet_import::ImportedCharacter;

use super::error::SheetImportError;

fn db(error: impl std::fmt::Display) -> SheetImportError {
    SheetImportError::Database(error.to_string())
}

/// Spec 127 (T044): the stack a sheet read runs on. The pdf crate refuses
/// nesting past 64 levels before it recurses, compressed object streams and
/// the repair path included (research.md R3, follow-up 2026-12-23); this is
/// headroom for the readers' own work.
pub const READ_STACK: usize = 8 * 1024 * 1024;

/// Reading a PDF is CPU work and recursive: it runs off the async runtime,
/// on a thread with [`READ_STACK`], and a panic in it is contained.
pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SheetImportError> + Send + 'static,
) -> Result<T, SheetImportError> {
    crate::resilience::blocking::run_with_stack(READ_STACK, work)
        .await
        .map_err(db)?
}

/// [`read_natively`] the way every server path calls it: on its own stack.
pub async fn read_off_runtime(
    system: String,
    bytes: Vec<u8>,
) -> Result<(ImportedCharacter, Value), SheetImportError> {
    blocking(move || read_natively(&system, &bytes)).await
}

/// The system's readers in order: one that does not recognise the document
/// passes it on; any other refusal is the answer.
pub fn read_natively(
    system: &str,
    bytes: &[u8],
) -> Result<(ImportedCharacter, Value), SheetImportError> {
    let slot = contribution_for(system)
        .and_then(|contribution| contribution.sheet_import)
        .ok_or(SheetImportError::NoMapping)?;
    let mut last = SheetImportError::sheet(
        "SHEET_NOT_RECOGNISED",
        "This is not a sheet this game system can read.",
    );
    for reader in slot.readers {
        match reader.read(bytes) {
            Ok(json) => {
                let value: Value = serde_json::from_str(&json)
                    .map_err(|e| SheetImportError::sheet("SHEET_UNREADABLE", e.to_string()))?;
                let reading = serde_json::from_value(value.clone())
                    .map_err(|e| SheetImportError::sheet("SHEET_UNREADABLE", e.to_string()))?;
                return Ok((reading, value));
            }
            Err(failure) if failure.code == "SHEET_NOT_RECOGNISED" => {
                last = SheetImportError::sheet(failure.code, failure.message);
            }
            Err(failure) => {
                if failure.message == thunderforge_pdf::PdfError::TooDeeplyNested.to_string() {
                    crate::resilience::refusal::Refusal::new(
                        crate::resilience::refusal::RefusalReason::Nesting,
                        thunderforge_pdf::MAX_NESTING as u64,
                    )
                    .count();
                }
                return Err(SheetImportError::sheet(failure.code, failure.message));
            }
        }
    }
    Err(last)
}
