-- Reverses 2026-12-13-100000-0000_objectives. Objectives, their reveals,
-- their links and their log go with them.
DROP TABLE IF EXISTS world_objective_log;

DELETE FROM world_lore_links
    WHERE source_objective_id IS NOT NULL OR source_objective_task_id IS NOT NULL;
DELETE FROM world_lore_links WHERE target_kind = 'objective';
ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_check
    CHECK (num_nonnulls(target_lore_entry_id, target_actor_id, target_item_id,
                        target_ability_id, target_scene_id) <= 1);
ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_target_kind_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_target_kind_check
    CHECK (target_kind IN ('lore_entry', 'actor', 'item', 'ability', 'scene', 'unresolved'));
ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_one_source;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_one_source CHECK (
    num_nonnulls(source_lore_entry_id, source_actor_id, source_item_id, source_scene_id) = 1
);
ALTER TABLE world_lore_links
    DROP COLUMN target_objective_id,
    DROP COLUMN source_objective_task_id,
    DROP COLUMN source_objective_id;

DELETE FROM world_reveals WHERE target_kind IN ('objective', 'objective_task');
ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_once;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_once UNIQUE NULLS NOT DISTINCT
    (target_kind, target_actor_id, target_lore_entry_id, to_actor_id);
ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_one_target;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_one_target CHECK (
    (target_kind = 'actor' AND target_actor_id IS NOT NULL AND target_lore_entry_id IS NULL)
    OR (target_kind = 'lore_entry' AND target_lore_entry_id IS NOT NULL AND target_actor_id IS NULL)
);
ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_target_kind_check;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_target_kind_check
    CHECK (target_kind IN ('actor', 'lore_entry'));
ALTER TABLE world_reveals
    DROP COLUMN target_objective_task_id,
    DROP COLUMN target_objective_id;

DROP TABLE IF EXISTS world_objective_tasks;
DROP TABLE IF EXISTS world_objectives;
