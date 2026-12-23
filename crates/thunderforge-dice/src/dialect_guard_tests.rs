//! Spec 128 FR-002: nothing reaches the shared crate's default dialect.
//!
//! clippy's `disallowed-methods` (clippy.toml) refuses the default-dialect
//! entry points by name. This is the backstop: only this crate may depend on
//! `mbr-dice` or name `mbr_dice`, and through it a formula reads the
//! ThunderForge way.

use std::path::{Path, PathBuf};

use crate::{DiceFormula, PlaceholderBindings, ResolutionKind, resolve};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// Every file under `dir` named by `keep`, skipping build output, packages
/// and checkouts nested inside this one.
fn files(dir: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !matches!(
                name.as_ref(),
                "target" | "node_modules" | "dist" | ".git" | ".claude" | "pkg"
            ) {
                files(&path, keep, out);
            }
        } else if keep(&path) {
            out.push(path);
        }
    }
}

/// The files outside this crate that mention `needle`.
fn mentions_outside_this_crate(keep: &dyn Fn(&Path) -> bool, needle: &str) -> Vec<String> {
    let root = workspace_root();
    let own = Path::new(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .unwrap();
    let mut found = Vec::new();
    for dir in ["crates", "apps", "packs", "packages"] {
        files(&root.join(dir), keep, &mut found);
    }
    found
        .into_iter()
        .filter(|path| !path.starts_with(&own))
        .filter(|path| {
            std::fs::read_to_string(path)
                .map(|text| text.contains(needle))
                .unwrap_or(false)
        })
        .map(|path| path.strip_prefix(&root).unwrap().display().to_string())
        .collect()
}

#[test]
fn only_this_crate_depends_on_the_shared_dice() {
    let manifests = mentions_outside_this_crate(
        &|p| p.file_name().is_some_and(|n| n == "Cargo.toml"),
        "mbr-dice",
    );
    assert!(
        manifests.is_empty(),
        "depend on thunderforge-dice, which pins the ThunderForge dialect, not mbr-dice: {manifests:?}"
    );
    let sources =
        mentions_outside_this_crate(&|p| p.extension().is_some_and(|e| e == "rs"), "mbr_dice");
    assert!(
        sources.is_empty(),
        "use thunderforge_dice, which pins the ThunderForge dialect, not mbr_dice: {sources:?}"
    );
}

fn total(formula: &str) -> Result<ResolutionKind, crate::FormulaError> {
    let parsed = DiceFormula::parse(formula)?;
    let bindings = PlaceholderBindings::new();
    // Always the highest face: next_u32 of all ones.
    let mut rng = High;
    resolve(&parsed, &bindings, &mut rng).map(|r| r.kind)
}

struct High;

impl rand_core::TryRng for High {
    type Error = std::convert::Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(u32::MAX)
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(u64::MAX)
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        dest.fill(0xff);
        Ok(())
    }
}

/// Formulas the two dialects read differently read the ThunderForge way.
#[test]
fn formulas_read_in_the_thunderforge_dialect() {
    // `dc` alone is a coin here; the default dialect refuses it.
    assert!(DiceFormula::parse("1d20 + dc").is_ok());
    // A fractional modifier number reads here; the default refuses it.
    assert!(DiceFormula::parse("4d6x5.5").is_ok());
    // The ThunderForge limit on sides, not the default's u32::MAX.
    assert_eq!(total("1d10001"), Err(crate::FormulaError::DieTooLarge));
}
