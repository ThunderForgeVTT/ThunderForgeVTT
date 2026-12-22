-- Spec 126 US2 (R6, R7): what a save needs to be settled later and shown.
-- A save waiting for its player's roll (R7) or a Game Master's modifier
-- keeps the declaration it is judged by and the damage its action rolled;
-- every save keeps the name of what caused it, the part of its outcome left
-- to the table, and the standing modifiers it could only remind of (US2-6).
ALTER TABLE world_saves
    ADD COLUMN source_name TEXT NULL,
    ADD COLUMN ruling TEXT NULL,
    ADD COLUMN reminders TEXT[] NOT NULL DEFAULT '{}',
    -- The `SaveDecl` it is judged by.
    ADD COLUMN decl JSONB NULL,
    -- The action's damage before the outcome halved or dropped it.
    ADD COLUMN damage_rolled INTEGER NULL;
