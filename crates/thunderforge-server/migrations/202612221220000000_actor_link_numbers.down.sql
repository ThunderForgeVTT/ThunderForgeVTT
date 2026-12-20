ALTER TABLE world_actor_inventory DROP COLUMN IF EXISTS attack;
ALTER TABLE world_actor_abilities
    DROP COLUMN IF EXISTS attack,
    DROP COLUMN IF EXISTS details;
