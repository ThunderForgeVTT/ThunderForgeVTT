-- Spec 131: whether a character is a woman, a man or something else, kept
-- beside its short description. Null: nobody has answered yet.
ALTER TABLE actor_reference_sheets
    ADD COLUMN depicted_as TEXT
        CHECK (depicted_as IN ('woman', 'man', 'something_else')),
    -- The person's own words, for something else.
    ADD COLUMN depicted_words TEXT CHECK (char_length(depicted_words) BETWEEN 1 AND 60),
    ADD CONSTRAINT actor_reference_sheets_depicted
        CHECK (depicted_words IS NULL OR depicted_as IS NOT DISTINCT FROM 'something_else');

-- The answer a sheet was asked for with, until it is approved or uploaded.
-- A row made before this migration has none.
ALTER TABLE image_generation_jobs
    ADD COLUMN depicted_as TEXT
        CHECK (depicted_as IN ('woman', 'man', 'something_else')),
    ADD COLUMN depicted_words TEXT CHECK (char_length(depicted_words) BETWEEN 1 AND 60),
    ADD CONSTRAINT image_generation_jobs_depicted CHECK (
        (depicted_as IS NULL OR target_kind = 'actor_sheet')
        AND (depicted_words IS NULL OR depicted_as IS NOT DISTINCT FROM 'something_else'));

ALTER TABLE image_upload_tickets
    ADD COLUMN depicted_as TEXT
        CHECK (depicted_as IN ('woman', 'man', 'something_else')),
    ADD COLUMN depicted_words TEXT CHECK (char_length(depicted_words) BETWEEN 1 AND 60),
    ADD CONSTRAINT image_upload_tickets_depicted CHECK (
        (depicted_as IS NULL OR target_kind = 'actor_sheet')
        AND (depicted_words IS NULL OR depicted_as IS NOT DISTINCT FROM 'something_else'));

-- A sheet needs no words beyond its short description.
ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_prompt_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_prompt_check
    CHECK (char_length(prompt) <= 2000 AND (prompt <> '' OR target_kind = 'actor_sheet'));
