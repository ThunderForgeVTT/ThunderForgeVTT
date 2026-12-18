ALTER TABLE assistant_import_links
    DROP CONSTRAINT IF EXISTS assistant_import_links_sheet_actor,
    DROP COLUMN IF EXISTS actor_id,
    DROP COLUMN IF EXISTS kind;
ALTER TABLE actor_imports
    DROP COLUMN IF EXISTS assistant_client,
    DROP COLUMN IF EXISTS assistant_connection_id,
    DROP COLUMN IF EXISTS dndbeyond_character_id,
    DROP COLUMN IF EXISTS source;
ALTER TABLE world_actors DROP COLUMN IF EXISTS dndbeyond_link;
DROP TABLE IF EXISTS dndbeyond_import_jobs;
DROP TABLE IF EXISTS user_credentials;
DROP TABLE IF EXISTS dndbeyond_connections;
