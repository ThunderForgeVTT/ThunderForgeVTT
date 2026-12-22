-- Spec 126 R8: an ability's or item's rules (a save, its outcomes, repeats,
-- concentration, duration, the parts of its rule text, a widened critical
-- range), as a typed JSONB block `thunderforge_rules::block::RulesBlock`
-- validates against the world's system on write. Compendium entries carry
-- one too, read by the importer (R17). Damage effects gain a damage type the
-- system declares (R10); null is untyped and never adjusted.

ALTER TABLE world_abilities ADD COLUMN rules JSONB NULL;
ALTER TABLE world_items ADD COLUMN rules JSONB NULL;
ALTER TABLE compendium_entries ADD COLUMN rules JSONB NULL;

ALTER TABLE world_ability_effects ADD COLUMN damage_type TEXT NULL;
ALTER TABLE world_item_effects ADD COLUMN damage_type TEXT NULL;
