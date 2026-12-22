-- Back to spec 049's guard. Anchored entries read since lose their text
-- first, or the constraint could not be added back.
UPDATE compendium_entries SET prose_text = NULL
 WHERE prose_text IS NOT NULL AND field_values <> '{}'::jsonb;

ALTER TABLE compendium_entries ADD CONSTRAINT compendium_entries_prose_has_no_fields CHECK (
    prose_text IS NULL OR field_values = '{}'::jsonb
);
