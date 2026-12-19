-- Spec 119 FR-002: what the character chose for a feature, read from a
-- sheet's choice line ("Protector" under Divine Order). Null when the sheet
-- says nothing, which a re-import leaves as it is.
ALTER TABLE world_actor_abilities
    ADD COLUMN IF NOT EXISTS choice varchar(200);
