-- Spec 108 US2: other names for a lore entry. A link to an alias goes to
-- its entry; an alias names one entry in a world, and never another
-- entry's title (checked by the mutation, since titles may change).
CREATE TABLE world_lore_aliases (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    alias TEXT NOT NULL CHECK (char_length(alias) BETWEEN 1 AND 120),
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX world_lore_aliases_one_per_world
    ON world_lore_aliases (world_id, lower(alias));
CREATE INDEX world_lore_aliases_entry ON world_lore_aliases (lore_entry_id);
