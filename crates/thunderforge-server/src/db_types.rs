use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
// The type name is quoted: sqlx resolves it with `to_regtype`, which folds
// case otherwise.
#[derive(sqlx::Type)]
#[sqlx(type_name = "\"PolicyEffect\"", rename_all = "PascalCase")]
pub enum PolicyEffectEnum {
    Allow,
    Deny,
}

/// Spec 002: distinguishes a map-import background image from a
/// paste-to-canvas image within the shared `canvas_image_assets` table
/// (FR-018 — one storage mechanism, not two).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
// The migration
// (`CREATE TYPE "CanvasImageAssetKind" AS ENUM ('Background', 'Pasted')`)
// uses PascalCase to match this codebase's existing Postgres-enum
// convention (see `PolicyEffect`'s 'Allow'/'Deny'), so this must be
// declared explicitly or every insert/select fails at the DB with
// "invalid input value for enum" (caught by this feature's own
// integration tests, not by `cargo check` — enum string mismatches are
// invisible to the type checker).
// The type name is quoted: sqlx resolves it with `to_regtype`, which folds
// case otherwise.
#[derive(sqlx::Type)]
#[sqlx(type_name = "\"CanvasImageAssetKind\"", rename_all = "PascalCase")]
pub enum CanvasImageAssetKindEnum {
    Background,
    Pasted,
}
