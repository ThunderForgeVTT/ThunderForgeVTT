-- Spec 113 US1/US2: lore that links itself.

-- FR-001: names become links on save unless the Game Master switches it off.
ALTER TABLE worlds ADD COLUMN lore_auto_link BOOLEAN NOT NULL DEFAULT true;

-- Research R3: a link a save made, so the editor can offer to undo it. One
-- per target per entry: only the first mention is linked (FR-002).
CREATE TABLE world_lore_auto_links (
    lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    target_lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    words TEXT NOT NULL,
    revision_id UUID NOT NULL REFERENCES world_lore_revisions(id) ON DELETE CASCADE,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (lore_entry_id, target_lore_entry_id)
);
CREATE INDEX world_lore_auto_links_target ON world_lore_auto_links (target_lore_entry_id);

-- Research R4: undoing an automatic link or rejecting a proposal stops that
-- source linking that target automatically again (FR-005, FR-009).
CREATE TABLE world_lore_link_refusals (
    source_lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    target_lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (source_lore_entry_id, target_lore_entry_id)
);
CREATE INDEX world_lore_link_refusals_target ON world_lore_link_refusals (target_lore_entry_id);
