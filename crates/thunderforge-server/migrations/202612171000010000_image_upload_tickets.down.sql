-- Back to spec 110's lore-only table: other tickets have nowhere to go.
DELETE FROM image_upload_tickets WHERE target_kind <> 'lore';
DELETE FROM image_upload_tickets t
    WHERE NOT EXISTS (SELECT 1 FROM world_lore_entries e WHERE e.id = t.target_id);
UPDATE image_upload_tickets t SET asset_id = NULL
    WHERE asset_id IS NOT NULL
      AND NOT EXISTS (SELECT 1 FROM world_lore_image_assets a WHERE a.id = t.asset_id);

ALTER TABLE image_upload_tickets DROP COLUMN role, DROP COLUMN target_kind;
ALTER TABLE image_upload_tickets RENAME COLUMN target_id TO lore_entry_id;
ALTER TABLE image_upload_tickets
    ADD CONSTRAINT lore_image_upload_tickets_lore_entry_id_fkey
        FOREIGN KEY (lore_entry_id) REFERENCES world_lore_entries (id) ON DELETE CASCADE,
    ADD CONSTRAINT lore_image_upload_tickets_asset_id_fkey
        FOREIGN KEY (asset_id) REFERENCES world_lore_image_assets (id) ON DELETE SET NULL;

ALTER INDEX image_upload_tickets_user RENAME TO lore_image_upload_tickets_user;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT image_upload_tickets_connection_id_fkey TO lore_image_upload_tickets_connection_id_fkey;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT image_upload_tickets_user_id_fkey TO lore_image_upload_tickets_user_id_fkey;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT image_upload_tickets_token_hash_key TO lore_image_upload_tickets_token_hash_key;
ALTER TABLE image_upload_tickets
    RENAME CONSTRAINT image_upload_tickets_pkey TO lore_image_upload_tickets_pkey;
ALTER TABLE image_upload_tickets RENAME TO lore_image_upload_tickets;
