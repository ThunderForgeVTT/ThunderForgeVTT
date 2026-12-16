-- Spec 105: links are written from more than lore (FR-022, FR-023): the
-- descriptions of characters and items, and scene summaries, and they may
-- lead to a scene. A row has exactly one source.
ALTER TABLE world_lore_links
    ALTER COLUMN source_lore_entry_id DROP NOT NULL,
    ADD COLUMN source_actor_id UUID REFERENCES world_actors(id) ON DELETE CASCADE,
    ADD COLUMN source_item_id UUID REFERENCES world_items(id) ON DELETE CASCADE,
    ADD COLUMN source_scene_id UUID REFERENCES scenes(scene_id) ON DELETE CASCADE,
    ADD COLUMN target_scene_id UUID REFERENCES scenes(scene_id) ON DELETE SET NULL,
    ADD CONSTRAINT world_lore_links_one_source CHECK (
        num_nonnulls(source_lore_entry_id, source_actor_id, source_item_id, source_scene_id) = 1
    );

ALTER TABLE world_lore_links DROP CONSTRAINT IF EXISTS world_lore_links_target_kind_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_target_kind_check
    CHECK (target_kind IN ('lore_entry', 'actor', 'item', 'ability', 'scene', 'unresolved'));

ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_check
    CHECK (num_nonnulls(target_lore_entry_id, target_actor_id, target_item_id,
                        target_ability_id, target_scene_id) <= 1);

CREATE INDEX world_lore_links_source_actor_id_idx ON world_lore_links(source_actor_id);
CREATE INDEX world_lore_links_source_item_id_idx ON world_lore_links(source_item_id);
CREATE INDEX world_lore_links_source_scene_id_idx ON world_lore_links(source_scene_id);
CREATE INDEX world_lore_links_target_scene_id_idx ON world_lore_links(target_scene_id);
