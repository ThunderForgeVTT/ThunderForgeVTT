-- Spec 113 US4: where an imported entry or recap came from, so a re-run can
-- match it and tell whether anyone has edited it since (FR-022, FR-027).
CREATE TABLE world_lore_import_sources (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    source TEXT NOT NULL CHECK (char_length(btrim(source)) BETWEEN 1 AND 200),
    path TEXT NOT NULL CHECK (char_length(path) BETWEEN 1 AND 1000),
    lore_entry_id UUID REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    session_recap_id UUID REFERENCES world_session_recaps(id) ON DELETE CASCADE,
    imported_revision_id UUID,
    imported_at TIMESTAMP NOT NULL,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((lore_entry_id IS NULL) <> (session_recap_id IS NULL))
);
CREATE UNIQUE INDEX world_lore_import_sources_path_once
    ON world_lore_import_sources (world_id, source, path);
CREATE INDEX world_lore_import_sources_entry ON world_lore_import_sources (lore_entry_id);
