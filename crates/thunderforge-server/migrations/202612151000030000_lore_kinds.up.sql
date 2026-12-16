-- Spec 108 US3: an entry's kind and the facts its infobox shows.
CREATE TABLE world_lore_kinds (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 60),
    -- Ordered [{"key", "label", "gmOnly"}], keys unique (checked on write).
    fields JSONB NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(fields) = 'array'),
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX world_lore_kinds_name_once ON world_lore_kinds (world_id, lower(btrim(name)));

-- A built-in kind's key (location, person, faction, item, event) or a
-- custom kind's id. Values outlive the field that asked for them (FR-025).
ALTER TABLE world_lore_entries
    ADD COLUMN kind TEXT,
    ADD COLUMN field_values JSONB NOT NULL DEFAULT '{}'::jsonb
        CHECK (jsonb_typeof(field_values) = 'object');
CREATE INDEX world_lore_entries_kind_idx ON world_lore_entries (world_id, kind);
