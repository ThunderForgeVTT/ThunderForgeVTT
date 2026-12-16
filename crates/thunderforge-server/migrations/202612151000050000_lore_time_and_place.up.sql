-- Spec 108 US5: the world's calendar, dates on entries, and entries
-- pinned to the world's map.

CREATE TABLE world_calendars (
    world_id UUID PRIMARY KEY REFERENCES worlds(id) ON DELETE CASCADE,
    -- [{name, days}]: 1-24 months of 1-100 days (checked on write).
    months JSONB NOT NULL CHECK (jsonb_typeof(months) = 'array'),
    -- [{name, startYear}], in order of startYear.
    eras JSONB NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(eras) = 'array'),
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMP NOT NULL DEFAULT now()
);

ALTER TABLE world_lore_entries
    ADD COLUMN date_start_year INT,
    ADD COLUMN date_start_month INT,
    ADD COLUMN date_start_day INT,
    ADD COLUMN date_end_year INT,
    ADD COLUMN date_end_month INT,
    ADD COLUMN date_end_day INT,
    ADD CONSTRAINT world_lore_entries_date_shape CHECK (
        (date_start_month IS NULL OR date_start_year IS NOT NULL)
        AND (date_start_day IS NULL OR date_start_month IS NOT NULL)
        AND (date_end_year IS NULL OR date_start_year IS NOT NULL)
        AND (date_end_month IS NULL OR date_end_year IS NOT NULL)
        AND (date_end_day IS NULL OR date_end_month IS NOT NULL)
    );

CREATE INDEX world_lore_entries_dated
    ON world_lore_entries (world_id, date_start_year)
    WHERE date_start_year IS NOT NULL;

CREATE TABLE world_lore_map_pins (
    lore_entry_id UUID PRIMARY KEY REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    x REAL NOT NULL CHECK (x >= 0 AND x <= 1),
    y REAL NOT NULL CHECK (y >= 0 AND y <= 1),
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX world_lore_map_pins_world ON world_lore_map_pins (world_id);
