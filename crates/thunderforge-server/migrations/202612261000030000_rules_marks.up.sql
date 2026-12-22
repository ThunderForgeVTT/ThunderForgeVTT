-- Spec 126 R13: a Game Master's "needs a ruling" on a rules entry. It forces
-- the status to "needs a ruling" and is counted separately; nothing here can
-- raise a status (FR-032). Conditions are keyed by their id.

CREATE TABLE world_rules_marks (
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    entry_kind TEXT NOT NULL CHECK (entry_kind IN ('ability', 'item', 'compendium_entry', 'condition')),
    entry_id TEXT NOT NULL,
    note TEXT NULL CHECK (note IS NULL OR char_length(note) <= 500),
    created_by UUID NOT NULL REFERENCES users(id),
    updated_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (world_id, entry_kind, entry_id)
);
