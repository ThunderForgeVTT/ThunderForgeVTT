-- Spec 126 US3 (R10): a save's damage by typed part, so each target's traits
-- adjust each part on its own, also when its save is settled later (R7).
-- `[{ "damageType": "fire" | null, "rolled": 8 }]`, null when the action
-- rolled no damage or rolled it before this column existed.
ALTER TABLE world_saves
    ADD COLUMN damage_parts JSONB NULL;
