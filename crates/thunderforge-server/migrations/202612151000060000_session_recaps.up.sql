-- Spec 108 US5: the Game Master's account of each session, its links
-- stored like lore's so an entry knows the last session it came up in.

CREATE TABLE world_session_recaps (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    number INT NOT NULL CHECK (number >= 1),
    title TEXT NOT NULL CHECK (char_length(btrim(title)) BETWEEN 1 AND 200),
    played_on DATE,
    body TEXT NOT NULL DEFAULT '' CHECK (char_length(body) <= 100000),
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMP NOT NULL DEFAULT now(),
    updated_at TIMESTAMP NOT NULL DEFAULT now(),
    CONSTRAINT world_session_recaps_number UNIQUE (world_id, number)
);

ALTER TABLE world_lore_links
    ADD COLUMN source_session_recap_id UUID REFERENCES world_session_recaps(id) ON DELETE CASCADE;

ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_one_source;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_one_source CHECK (
    num_nonnulls(source_lore_entry_id, source_actor_id, source_item_id, source_scene_id,
                 source_objective_id, source_objective_task_id, source_session_recap_id) = 1
);

CREATE INDEX world_lore_links_source_session_recap_idx
    ON world_lore_links(source_session_recap_id);
