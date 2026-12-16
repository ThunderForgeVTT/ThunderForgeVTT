-- Reverses 2026-12-12-100002-0000_link_sources. Links written outside lore
-- are dropped with their columns.
DELETE FROM world_lore_links WHERE source_lore_entry_id IS NULL;
DELETE FROM world_lore_links WHERE target_kind = 'scene';
ALTER TABLE world_lore_links DROP CONSTRAINT IF EXISTS world_lore_links_target_kind_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_target_kind_check
    CHECK (target_kind IN ('lore_entry', 'actor', 'item', 'ability', 'unresolved'));
ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_check
    CHECK (num_nonnulls(target_lore_entry_id, target_actor_id, target_item_id,
                        target_ability_id) <= 1);
ALTER TABLE world_lore_links
    DROP CONSTRAINT IF EXISTS world_lore_links_one_source,
    DROP COLUMN IF EXISTS target_scene_id,
    DROP COLUMN IF EXISTS source_scene_id,
    DROP COLUMN IF EXISTS source_item_id,
    DROP COLUMN IF EXISTS source_actor_id,
    ALTER COLUMN source_lore_entry_id SET NOT NULL;
