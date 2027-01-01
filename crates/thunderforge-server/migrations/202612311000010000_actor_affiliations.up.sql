-- Spec 132: where an actor belongs, its home town and its faction. Each is a
-- lore entry of its world or a plain text, never both. A table of its own
-- rather than columns on world_actors, which some twenty queries name in full.
CREATE TABLE world_actor_affiliations (
    actor_id UUID NOT NULL REFERENCES world_actors(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('home', 'faction')),
    lore_entry_id UUID REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    text TEXT CHECK (text = btrim(text) AND char_length(text) BETWEEN 1 AND 120),
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (actor_id, kind),
    CONSTRAINT world_actor_affiliations_one_of
        CHECK (num_nonnulls(lore_entry_id, text) = 1)
);

-- "Who lives here", and the cascade when an entry is deleted.
CREATE INDEX idx_world_actor_affiliations_lore_entry
    ON world_actor_affiliations (lore_entry_id)
    WHERE lore_entry_id IS NOT NULL;
