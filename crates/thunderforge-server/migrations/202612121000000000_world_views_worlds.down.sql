-- Reverses 2026-12-12-100000-0000_world_views_worlds. The session notes were
-- never touched, so nothing is lost but the recap's own edits.
ALTER TABLE worlds
    DROP COLUMN IF EXISTS link_previews,
    DROP COLUMN IF EXISTS players_recap_updated_at,
    DROP COLUMN IF EXISTS players_recap;
