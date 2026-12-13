//! Reading a system's `rewards` block (spec 106 R6), cached like
//! `combat/manifest.rs`: a running server's manifests do not change under
//! it, and every grant reads the block.
//!
//! Absent, unreadable or malformed all read as "no rewards block": the
//! Game Master is offered items, boons and text. Install-time validation
//! (`thunderforge_pack_system_spec::rewards`) is where a bad block is
//! reported to whoever wrote it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub use thunderforge_pack_system_spec::rewards::{RewardUnit, RewardUnitKind, SystemRewards};

type Key = (String, String);

fn cache() -> &'static Mutex<HashMap<Key, Arc<SystemRewards>>> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Arc<SystemRewards>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The block in a manifest already in hand.
pub fn rewards_from_manifest(manifest: &serde_json::Value) -> SystemRewards {
    manifest
        .get("rewards")
        .filter(|b| !b.is_null())
        .and_then(|b| serde_json::from_value(b.clone()).ok())
        .unwrap_or_default()
}

/// A system's `rewards` block, read once and kept.
pub fn rewards_for_system(systems_dir: &str, system_id: &str) -> Arc<SystemRewards> {
    let key = (systems_dir.to_string(), system_id.to_string());
    if let Some(found) = cache().lock().ok().and_then(|map| map.get(&key).cloned()) {
        return found;
    }
    let path = std::path::Path::new(systems_dir)
        .join(system_id)
        .join("system.json");
    let block = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .map(|manifest| rewards_from_manifest(&manifest))
        .unwrap_or_default();
    let block = Arc::new(block);
    if let Ok(mut map) = cache().lock() {
        map.insert(key, block.clone());
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled() -> String {
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../packs/systems").to_string()
    }

    #[test]
    fn the_bundled_packs_declare_what_they_keep() {
        let dnd = rewards_for_system(&bundled(), "dnd5e");
        let ids: Vec<&str> = dnd.units().map(|(_, u)| u.id.as_str()).collect();
        assert_eq!(ids, vec!["cp", "sp", "ep", "gp", "pp", "xp"]);

        let shoes = rewards_for_system(&bundled(), "roll_for_shoes");
        assert!(shoes.currency.is_empty());
        assert_eq!(shoes.advancement.len(), 1);

        let blades = rewards_for_system(&bundled(), "blades_in_the_dark");
        assert_eq!(blades.currency.len(), 1);
        assert!(blades.advancement.is_empty());
    }

    #[test]
    fn a_system_without_a_block_or_a_manifest_declares_nothing() {
        assert!(
            rewards_for_system(&bundled(), "genie")
                .units()
                .next()
                .is_none()
        );
        assert!(
            rewards_for_system(&bundled(), "no-such-system")
                .units()
                .next()
                .is_none()
        );
    }
}
