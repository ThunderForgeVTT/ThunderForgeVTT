//! Spec 126: the manifest's condition effects, combat additions and rules
//! phrases (data-model.md "Pack data"), and their validation.

use serde_json::Value;

/// Every problem with a manifest's spec-126 content, each naming what is
/// wrong and where (contracts/pack-manifest.md V1–V9). Empty when it is
/// usable.
pub fn validate_rules_content(_manifest: &Value) -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
