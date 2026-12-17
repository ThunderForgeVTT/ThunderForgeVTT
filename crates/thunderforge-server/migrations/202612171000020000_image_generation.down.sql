DELETE FROM image_upload_tickets WHERE target_kind = 'generation';
ALTER TABLE image_upload_tickets DROP CONSTRAINT image_upload_tickets_target_kind_check;
ALTER TABLE image_upload_tickets ADD CONSTRAINT image_upload_tickets_target_kind_check
    CHECK (target_kind IN ('lore', 'actor', 'world', 'scene'));

DROP TABLE image_generation_jobs;
DROP TABLE local_ai_keys;
