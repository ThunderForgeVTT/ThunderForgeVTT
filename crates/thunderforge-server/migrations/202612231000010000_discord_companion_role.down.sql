-- Take back this database's grants. The role itself is dropped only when no
-- other database still grants it anything; otherwise it is left, and said.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'thunderforge_discord') THEN
        RETURN;
    END IF;

    REVOKE ALL ON discord_requests, discord_posts, discord_companion_view,
        discord_role_limits, discord_links, discord_companion_state
        FROM thunderforge_discord;

    BEGIN
        DROP ROLE thunderforge_discord;
    EXCEPTION
        WHEN dependent_objects_still_exist OR insufficient_privilege THEN
            RAISE NOTICE 'thunderforge_discord was kept: %', SQLERRM;
    END;
END
$$;
