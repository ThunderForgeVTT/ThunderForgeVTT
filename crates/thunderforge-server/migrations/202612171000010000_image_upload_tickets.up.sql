-- Spec 111: spec 110's lore upload ticket serves every image a world has:
-- a lore entry's, an actor's (by role), the world's own (by role) and a
-- scene's (by kind). One table, one route; the target is named by a kind
-- and an id instead of a foreign key, so one column can name four tables.
-- A ticket lives ten minutes and its upload re-checks the target anyway.
ALTER TABLE lore_image_upload_tickets RENAME TO image_upload_tickets;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT lore_image_upload_tickets_pkey TO image_upload_tickets_pkey;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT lore_image_upload_tickets_token_hash_key TO image_upload_tickets_token_hash_key;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT lore_image_upload_tickets_user_id_fkey TO image_upload_tickets_user_id_fkey;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT lore_image_upload_tickets_connection_id_fkey TO image_upload_tickets_connection_id_fkey;
ALTER INDEX lore_image_upload_tickets_user RENAME TO image_upload_tickets_user;

ALTER TABLE image_upload_tickets
    DROP CONSTRAINT lore_image_upload_tickets_lore_entry_id_fkey,
    DROP CONSTRAINT lore_image_upload_tickets_asset_id_fkey;
ALTER TABLE image_upload_tickets RENAME COLUMN lore_entry_id TO target_id;

-- Spec 110's rows are lore tickets.
ALTER TABLE image_upload_tickets
    ADD COLUMN target_kind TEXT NOT NULL DEFAULT 'lore'
        CHECK (target_kind IN ('lore', 'actor', 'world', 'scene')),
    -- An actor's or the world's role, or a scene image's kind; NULL for lore.
    ADD COLUMN role TEXT;
ALTER TABLE image_upload_tickets ALTER COLUMN target_kind DROP DEFAULT;
