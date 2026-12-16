DROP INDEX IF EXISTS world_lore_entries_kind_idx;
ALTER TABLE world_lore_entries DROP COLUMN IF EXISTS field_values, DROP COLUMN IF EXISTS kind;
DROP TABLE IF EXISTS world_lore_kinds;
