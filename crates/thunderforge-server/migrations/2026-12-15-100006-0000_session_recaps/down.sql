DELETE FROM world_lore_links WHERE source_session_recap_id IS NOT NULL;
ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_one_source;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_one_source CHECK (
    num_nonnulls(source_lore_entry_id, source_actor_id, source_item_id, source_scene_id,
                 source_objective_id, source_objective_task_id) = 1
);
DROP INDEX world_lore_links_source_session_recap_idx;
ALTER TABLE world_lore_links DROP COLUMN source_session_recap_id;
DROP TABLE world_session_recaps;
