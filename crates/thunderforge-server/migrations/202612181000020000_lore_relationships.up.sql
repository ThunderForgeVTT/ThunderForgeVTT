-- Spec 113 US3: how entries are related.

-- A world's own relationship type (FR-035 to FR-039); built-in types are
-- constants in thunderforge-core, never rows.
CREATE TABLE world_lore_relationship_types (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    forward TEXT NOT NULL CHECK (char_length(btrim(forward)) BETWEEN 1 AND 60),
    reverse TEXT CHECK (reverse IS NULL OR char_length(btrim(reverse)) BETWEEN 1 AND 60),
    both_ways BOOLEAN NOT NULL DEFAULT false,
    retired_at TIMESTAMPTZ,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (both_ways = (reverse IS NULL))
);
CREATE UNIQUE INDEX world_lore_relationship_types_forward_once
    ON world_lore_relationship_types (world_id, lower(btrim(forward)));

CREATE TABLE world_lore_relationships (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    source_lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    target_lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    builtin_type TEXT,
    custom_type_id UUID REFERENCES world_lore_relationship_types(id) ON DELETE RESTRICT,
    note TEXT CHECK (note IS NULL OR char_length(note) <= 280),
    gm_only BOOLEAN NOT NULL DEFAULT false,
    via_assistant_write_id BIGINT,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((builtin_type IS NULL) <> (custom_type_id IS NULL)),
    CHECK (source_lore_entry_id <> target_lore_entry_id)
);
CREATE UNIQUE INDEX world_lore_relationships_builtin_once
    ON world_lore_relationships (source_lore_entry_id, target_lore_entry_id, builtin_type)
    WHERE builtin_type IS NOT NULL;
CREATE UNIQUE INDEX world_lore_relationships_custom_once
    ON world_lore_relationships (source_lore_entry_id, target_lore_entry_id, custom_type_id)
    WHERE custom_type_id IS NOT NULL;
CREATE INDEX world_lore_relationships_world ON world_lore_relationships (world_id);
CREATE INDEX world_lore_relationships_target ON world_lore_relationships (target_lore_entry_id);
CREATE INDEX world_lore_relationships_custom_type ON world_lore_relationships (custom_type_id);
