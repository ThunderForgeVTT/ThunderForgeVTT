-- Spec 123 (research D3, data-model.md "Role thunderforge_discord"): the
-- group role the companion connects through, holding exactly what it needs
-- and nothing else (FR-013). The operator makes the LOGIN role that is a
-- member of it (docs/guides/discord-companion.md).
--
-- Safe everywhere, with the feature on or off:
-- - The role is made only when the migrating role may make roles
--   (superuser or CREATEROLE). Where it may not, an existing role still gets
--   its grants; with no role at all this says so and changes nothing.
-- - Run again, it ends the same: the grants are revoked and given again.
-- - Roles belong to the whole cluster; grants to this database alone.
DO $$
DECLARE
    may_create boolean;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'thunderforge_discord') THEN
        SELECT rolsuper OR rolcreaterole INTO may_create
        FROM pg_roles WHERE rolname = current_user;

        IF NOT coalesce(may_create, false) THEN
            RAISE NOTICE 'thunderforge_discord was not created: the role running migrations (%) may not create roles. Create it as described in docs/guides/discord-companion.md (only needed to run the Discord companion), then run the migrations again or grant as that guide says.', current_user;
            RETURN;
        END IF;

        -- Databases of one cluster migrating at once (test shards) may race
        -- to make it; whoever loses finds it made.
        BEGIN
            CREATE ROLE thunderforge_discord NOLOGIN;
        EXCEPTION
            WHEN duplicate_object OR unique_violation THEN NULL;
        END;
    END IF;

    -- Start from nothing, so a second run grants exactly the same.
    REVOKE ALL ON discord_requests, discord_posts, discord_companion_view,
        discord_role_limits, discord_links, discord_companion_state
        FROM thunderforge_discord;

    -- Requests: write the asking columns; read back the outcome.
    GRANT INSERT (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
        ON discord_requests TO thunderforge_discord;
    GRANT SELECT ON discord_requests TO thunderforge_discord;
    -- Posts, already rendered for players.
    GRANT SELECT ON discord_posts TO thunderforge_discord;
    -- Which channel speaks for which world.
    GRANT SELECT ON discord_companion_view TO thunderforge_discord;
    GRANT SELECT ON discord_role_limits TO thunderforge_discord;
    -- Who is linked, and nothing else about them.
    GRANT SELECT (user_id, discord_user_id) ON discord_links TO thunderforge_discord;
    -- Its own state row (read back for the post cursor after a restart).
    GRANT SELECT, INSERT, UPDATE ON discord_companion_state TO thunderforge_discord;
END
$$;
