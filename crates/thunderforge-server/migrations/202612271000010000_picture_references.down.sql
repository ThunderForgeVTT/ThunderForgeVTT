-- Rows using the new values go first, then the old checks come back.
DELETE FROM image_upload_tickets WHERE target_kind IN ('actor_sheet', 'place_view');
ALTER TABLE image_upload_tickets DROP CONSTRAINT image_upload_tickets_subject;
ALTER TABLE image_upload_tickets DROP COLUMN subject;
ALTER TABLE image_upload_tickets DROP CONSTRAINT image_upload_tickets_target_kind_check;
ALTER TABLE image_upload_tickets ADD CONSTRAINT image_upload_tickets_target_kind_check
    CHECK (target_kind IN ('lore', 'actor', 'world', 'scene', 'generation'));

DELETE FROM image_generation_jobs
 WHERE target_kind IN ('actor_sheet', 'place_view')
    OR asset_kind = 'reference'
    OR reason_code = 'reference_unavailable';

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_reason_code_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_reason_code_check
    CHECK (reason_code IN (
        'generator_unreachable', 'workflow_refused', 'out_of_memory', 'bad_output',
        'unusable_picture', 'timeout', 'worker_silent', 'not_claimed', 'cancelled', 'other',
        'declined', 'lapsed', 'sharing_stopped'));

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_asset_kind_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_asset_kind_check
    CHECK (asset_kind IN ('lore_image', 'actor_image', 'world_image', 'canvas_image'));

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_subject;
ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_role;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_role CHECK (
    (target_kind = 'actor' AND target_role IN ('portrait', 'token'))
    OR (target_kind = 'world' AND target_role IN ('icon', 'header', 'background', 'map'))
    OR (target_kind = 'lore_entry' AND (target_role IS NULL OR target_role IN ('cover', 'lead')))
    OR (target_kind = 'scene' AND (target_role IS NULL OR target_role = 'background'))
);

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_target_kind_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_target_kind_check
    CHECK (target_kind IN ('lore_entry', 'actor', 'world', 'scene'));

ALTER TABLE image_generation_jobs DROP COLUMN subject, DROP COLUMN painted_prompt;
ALTER TABLE local_ai_keys DROP COLUMN reported_references;

DROP TABLE picture_reference_links;
DROP TABLE image_generation_references;
ALTER TABLE lore_place_views DROP CONSTRAINT lore_place_views_current;
ALTER TABLE actor_reference_sheets DROP CONSTRAINT actor_reference_sheets_current;
DROP TABLE picture_reference_versions;
DROP FUNCTION picture_reference_versions_orphan();
DROP TABLE picture_reference_orphans;
DROP TABLE lore_place_views;
DROP TABLE actor_reference_sheets;
