DROP TABLE IF EXISTS world_lore_player_notes;
ALTER TABLE world_lore_links DROP COLUMN IF EXISTS secret_key;
DROP TABLE IF EXISTS world_reveal_log;
DELETE FROM world_reveals WHERE target_kind = 'lore_secret';
ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_once;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_once UNIQUE NULLS NOT DISTINCT
    (target_kind, target_actor_id, target_lore_entry_id, target_objective_id,
     target_objective_task_id, to_actor_id);
ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_one_target;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_one_target CHECK (
    num_nonnulls(target_actor_id, target_lore_entry_id, target_objective_id,
                 target_objective_task_id) = 1
    AND (target_kind <> 'actor' OR target_actor_id IS NOT NULL)
    AND (target_kind <> 'lore_entry' OR target_lore_entry_id IS NOT NULL)
    AND (target_kind <> 'objective' OR target_objective_id IS NOT NULL)
    AND (target_kind <> 'objective_task' OR target_objective_task_id IS NOT NULL)
);
ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_target_kind_check;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_target_kind_check
    CHECK (target_kind IN ('actor', 'lore_entry', 'objective', 'objective_task'));
ALTER TABLE world_reveals DROP COLUMN IF EXISTS target_secret_key;
