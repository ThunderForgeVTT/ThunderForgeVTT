ALTER TABLE discord_registrations ALTER COLUMN post_choices
    SET DEFAULT '{"rolls": true, "sessions": true, "recaps": true, "joins": false}'::jsonb;
ALTER TABLE discord_posts DROP COLUMN channel_id;
ALTER TABLE discord_world_memory
    DROP COLUMN unregistered_by,
    DROP COLUMN unregistered_at;
DROP TABLE discord_link_sessions;
