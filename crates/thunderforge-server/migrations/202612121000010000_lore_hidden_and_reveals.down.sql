-- Reverses 2026-12-12-100001-0000_lore_hidden_and_reveals. Every entry is
-- visible to every member again, and what was shown is forgotten.
DROP TABLE IF EXISTS world_reveals;
ALTER TABLE world_lore_entries DROP COLUMN IF EXISTS hidden;
