-- Spec 105: a lore entry may be hidden (a draft or a secret), and the Game
-- Master may show a hidden NPC or lore entry to the whole party or to chosen
-- characters (FR-019, FR-020).
--
-- Every existing entry stays visible: before this, every member read every
-- entry, and nothing a player reads today may disappear.
ALTER TABLE world_lore_entries
    ADD COLUMN hidden BOOLEAN NOT NULL DEFAULT false;

-- One row per thing shown. `to_actor_id` NULL is the whole party, including
-- characters claimed later; otherwise the one character it was shown to.
-- Withdrawing deletes the row.
CREATE TABLE world_reveals (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    target_kind VARCHAR(16) NOT NULL CHECK (target_kind IN ('actor', 'lore_entry')),
    target_actor_id UUID REFERENCES world_actors(id) ON DELETE CASCADE,
    target_lore_entry_id UUID REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    to_actor_id UUID REFERENCES world_actors(id) ON DELETE CASCADE,
    created_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT world_reveals_one_target CHECK (
        (target_kind = 'actor' AND target_actor_id IS NOT NULL AND target_lore_entry_id IS NULL)
        OR (target_kind = 'lore_entry' AND target_lore_entry_id IS NOT NULL AND target_actor_id IS NULL)
    ),
    -- Showing the same thing to the same recipient twice is one reveal.
    CONSTRAINT world_reveals_once UNIQUE NULLS NOT DISTINCT
        (target_kind, target_actor_id, target_lore_entry_id, to_actor_id)
);

CREATE INDEX world_reveals_world_id_idx ON world_reveals(world_id);
CREATE INDEX world_reveals_to_actor_id_idx ON world_reveals(to_actor_id);
CREATE INDEX world_reveals_target_actor_id_idx ON world_reveals(target_actor_id);
CREATE INDEX world_reveals_target_lore_entry_id_idx ON world_reveals(target_lore_entry_id);
