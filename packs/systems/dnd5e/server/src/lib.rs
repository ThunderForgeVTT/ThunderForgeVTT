//! D&D 5e Server Package
//!
//! Backend implementation for D&D 5e ruleset for ThunderForgeVTT.
//! Provides data models, SRD reference data and validators.
//!
//! ## Architecture
//!
//! - **models.rs**: Base data structures (ability scores, skills, items)
//!   - Stored in PostgreSQL
//!   - Only BASE stats, never derived data
//!
//! - **srd.rs**: SRD reference data (skill definitions, classes, spell slots)
//!   - Used for derived data calculations on engine/web
//!   - Never stored in database
//!
//! - **stat_blocks.rs**: SRD creature stat blocks, and where each line of one
//!   is stored so the combat flow can use it
//!
//! - **sheet_import.rs**: bringing a D&D Beyond character in (spec 048):
//!   the reader's slot and the refine hook behind `sheetImport`
//!
//! - **validators.rs**: Validation for system-specific JSONB data (Phase 4.8.1)
//!   - Validates ability_data, resource_data, proficiency_data, trait_data, spell_data
//!   - Manifest-driven schema from system.json
//!   - Zero database migrations when adding new systems

pub mod content_refine;
/// Spec 126 T018: the 15 conditions act as SRD 5.2.1 says (data half of SC-001).
#[cfg(test)]
mod dnd5e_conditions_tests;
pub mod models;
#[cfg(test)]
mod registration_tests;
pub mod roll_facets;
pub mod rules;
#[cfg(test)]
mod rules_coverage_tests;
#[cfg(test)]
#[path = "rules_phrases_tests.rs"]
mod rules_phrases_tests;
pub mod sheet_import;
pub mod srd;
pub mod srd_content;
#[cfg(test)]
mod srd_content_tests;
pub mod stat_blocks;
pub mod validators;
mod validators_sheet;

pub use models::{AbilityScores, DnD5eItemData, Proficiencies};
pub use rules::{ability_modifier, proficiency_bonus, proficiency_bonus_for_challenge, DnD5eRules};
pub use srd::{get_class, get_skill, get_spell_slots};
pub use stat_blocks::{stat_blocks, StatBlock};
pub use validators::{
    validate_ability_data, validate_ability_data_for_registry, validate_proficiency_data,
    validate_proficiency_data_for_registry, validate_resource_data,
    validate_resource_data_for_registry, validate_spell_data, validate_spell_data_for_registry,
    validate_trait_data, validate_trait_data_for_registry, ValidationError,
};

/// D&D 5e System Version
pub const VERSION: &str = "0.1.0";

/// System ID for registration
pub const SYSTEM_ID: &str = "dnd5e";

// Spec 032 (FR-029): this pack declares what it contributes. Nothing in
// shared server code lists this system, names its id, or wires its
// validators — the server collects whatever contributions are linked in.
inventory::submit! {
    thunderforge_canvas_core::system_contribution::SystemContribution {
        ability_data: Some(validators::validate_ability_data_for_registry),
        resource_data: Some(validators::validate_resource_data_for_registry),
        proficiency_data: Some(validators::validate_proficiency_data_for_registry),
        trait_data: Some(validators::validate_trait_data_for_registry),
        spell_data: Some(validators::validate_spell_data_for_registry),
        rules: Some(|manifest| Box::new(crate::rules::DnD5eRules::from_manifest(manifest))),
        refine_content: Some(content_refine::refine),
        roll_facets: Some(&roll_facets::ROLL_FACETS),
        sheet_import: Some(&sheet_import::SHEET_IMPORT),
        ..thunderforge_canvas_core::system_contribution::SystemContribution::new(SYSTEM_ID)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_constants() {
        assert_eq!(SYSTEM_ID, "dnd5e");
        assert_eq!(VERSION, "0.1.0");
    }
}
