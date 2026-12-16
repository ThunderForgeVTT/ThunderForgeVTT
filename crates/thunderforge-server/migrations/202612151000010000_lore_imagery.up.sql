-- Spec 108 US1: an entry's cover (with a focal point every crop keeps in
-- frame), its lead image beside the opening paragraph, and its drop cap.
-- Both images are the entry's own uploaded lore images.
ALTER TABLE world_lore_entries
    ADD COLUMN cover_asset_id UUID REFERENCES world_lore_image_assets(id) ON DELETE SET NULL,
    ADD COLUMN cover_focal_x REAL NOT NULL DEFAULT 0.5
        CHECK (cover_focal_x >= 0 AND cover_focal_x <= 1),
    ADD COLUMN cover_focal_y REAL NOT NULL DEFAULT 0.5
        CHECK (cover_focal_y >= 0 AND cover_focal_y <= 1),
    ADD COLUMN lead_asset_id UUID REFERENCES world_lore_image_assets(id) ON DELETE SET NULL,
    ADD COLUMN lead_caption TEXT CHECK (char_length(lead_caption) <= 280),
    ADD COLUMN drop_cap BOOLEAN NOT NULL DEFAULT FALSE;
