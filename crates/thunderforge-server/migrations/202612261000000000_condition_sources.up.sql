-- Spec 126 R4: a condition held by a source, with a level.
--
-- A condition holds while any row holds it, so one applied by a Game Master
-- and again by a spell stays until both are gone (edge case: two sources).
-- `source_key` is 'manual' or the id of the active effect that imposed it
-- (R9). Implied conditions are derived when read, never stored, so ending
-- Paralyzed ends its Incapacitated and leaves one applied on its own
-- (FR-004). `level` is a levelled condition's (Exhaustion); the actor's level
-- for a condition is the highest over its rows. Existing rows become manual.

ALTER TABLE world_actor_conditions
    ADD COLUMN source_key TEXT NOT NULL DEFAULT 'manual',
    ADD COLUMN level SMALLINT NULL CHECK (level IS NULL OR level BETWEEN 1 AND 20);

ALTER TABLE world_actor_conditions DROP CONSTRAINT world_actor_conditions_pkey;
ALTER TABLE world_actor_conditions
    ADD CONSTRAINT world_actor_conditions_pkey PRIMARY KEY (actor_id, condition_id, source_key);
