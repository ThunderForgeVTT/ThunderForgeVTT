-- Spec 122: a character's own numbers live on its link to a piece, not on
-- the world's shared entry. `attack` is the character's printed attack
-- (to-hit, damage, save DC, as spec 046 effects); `details` the feature as
-- its sheet prints it, where that is the character's own (its choices'
-- text, or computed numbers). Null on every link written by hand.
ALTER TABLE world_actor_abilities
    ADD COLUMN IF NOT EXISTS details text,
    ADD COLUMN IF NOT EXISTS attack jsonb;
ALTER TABLE world_actor_inventory
    ADD COLUMN IF NOT EXISTS attack jsonb;
