-- A sheet asked for with no words gets some, then the old check comes back.
UPDATE image_generation_jobs SET prompt = '-' WHERE prompt = '';
ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_prompt_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_prompt_check
    CHECK (char_length(prompt) BETWEEN 1 AND 2000);

ALTER TABLE image_upload_tickets
    DROP CONSTRAINT image_upload_tickets_depicted,
    DROP COLUMN depicted_words,
    DROP COLUMN depicted_as;
ALTER TABLE image_generation_jobs
    DROP CONSTRAINT image_generation_jobs_depicted,
    DROP COLUMN depicted_words,
    DROP COLUMN depicted_as;
ALTER TABLE actor_reference_sheets
    DROP CONSTRAINT actor_reference_sheets_depicted,
    DROP COLUMN depicted_words,
    DROP COLUMN depicted_as;
