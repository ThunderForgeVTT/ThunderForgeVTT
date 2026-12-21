-- Spec 123 US6 and US2: linking a Discord account, and registering a world
-- in a Discord server.

-- A link being made (US6): the `state` sent to Discord and the PKCE
-- verifier, bound to the signed-in person who began it. Single use, short
-- lived. Never holds a Discord token: the link keeps only the account's id.
CREATE TABLE discord_link_sessions (
    state         text PRIMARY KEY,
    user_id       uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code_verifier text NOT NULL,
    redirect_uri  text NOT NULL,
    expires_at    timestamptz NOT NULL,
    consumed_at   timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX discord_link_sessions_expiry ON discord_link_sessions (expires_at);

-- Who unregistered a world, and when, so its Game Master is told on the
-- Connections page (US2 scenario 7). Kept with the world's choices.
ALTER TABLE discord_world_memory
    ADD COLUMN unregistered_at timestamptz,
    ADD COLUMN unregistered_by text
        CHECK (unregistered_by IN ('game_master', 'server_administrator'));

-- A post for a channel named outright rather than through the world's
-- registration: the channel told that its world was unregistered, after the
-- registration is gone (US2 scenario 9).
ALTER TABLE discord_posts ADD COLUMN channel_id text;

-- Owner, 2026-12-21: a newly registered world posts its rolls and nothing
-- else until its Game Master switches more on (FR-060).
ALTER TABLE discord_registrations ALTER COLUMN post_choices
    SET DEFAULT '{"rolls": true, "sessions": false, "recaps": false, "joins": false}'::jsonb;
