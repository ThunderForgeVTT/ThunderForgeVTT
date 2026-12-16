ALTER TABLE world_lore_revisions DROP COLUMN IF EXISTS via_assistant_write_id;
DROP VIEW IF EXISTS assistant_usage;
DROP TABLE IF EXISTS content_ai_writes;
DROP TABLE IF EXISTS content_ai_provenance;
