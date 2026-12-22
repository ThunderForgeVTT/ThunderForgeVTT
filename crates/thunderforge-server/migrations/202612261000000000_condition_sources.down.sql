-- One row per (actor, condition) again: the manual row if there is one,
-- else any, so a condition held only by an effect stays held.
DELETE FROM world_actor_conditions a
USING world_actor_conditions b
WHERE a.actor_id = b.actor_id
  AND a.condition_id = b.condition_id
  AND a.source_key <> b.source_key
  AND (
        (b.source_key = 'manual')
     OR (a.source_key <> 'manual' AND a.source_key > b.source_key)
  );

ALTER TABLE world_actor_conditions DROP CONSTRAINT world_actor_conditions_pkey;
ALTER TABLE world_actor_conditions
    ADD CONSTRAINT world_actor_conditions_pkey PRIMARY KEY (actor_id, condition_id);
ALTER TABLE world_actor_conditions
    DROP COLUMN level,
    DROP COLUMN source_key;
