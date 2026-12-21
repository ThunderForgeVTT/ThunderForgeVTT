-- Spec 123: the Discord companion (data-model.md). Every table here is
-- empty and unread until an operator runs the companion and switches
-- `feature.discord_companion` on; with the flag off nothing writes to them.
--
-- Discord ids (snowflakes) are text. Ids are uuid v7, made by whoever
-- inserts the row, except discord_posts.id, the companion's cursor.

-- A person's linked Discord account (US6). One Discord account, one person.
CREATE TABLE discord_links (
    user_id         uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    discord_user_id text NOT NULL UNIQUE,
    display_name    text NOT NULL DEFAULT '',
    linked_at       timestamptz NOT NULL DEFAULT now(),
    created_at      timestamptz NOT NULL DEFAULT now()
);

-- Per Discord server: whether it takes new registrations (US2, FR-032).
CREATE TABLE discord_server_settings (
    guild_id            text PRIMARY KEY,
    registrations_open  boolean NOT NULL DEFAULT true,
    companion_installed boolean NOT NULL DEFAULT false,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now()
);

-- A world registered in a Discord server (US2, US3). One server per world,
-- one world per channel (FR-030).
CREATE TABLE discord_registrations (
    world_id      uuid PRIMARY KEY REFERENCES worlds (id) ON DELETE CASCADE,
    guild_id      text NOT NULL,
    channel_id    text NOT NULL UNIQUE,
    registered_by uuid REFERENCES users (id) ON DELETE SET NULL,
    registered_at timestamptz NOT NULL DEFAULT now(),
    state         text NOT NULL DEFAULT 'registered' CHECK (state IN ('registered', 'broken')),
    broken_reason text,
    post_choices  jsonb NOT NULL
        DEFAULT '{"rolls": true, "sessions": true, "recaps": true, "joins": false}'::jsonb,
    role_loss     text NOT NULL DEFAULT 'tell' CHECK (role_loss IN ('tell', 'remove', 'nothing')),
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK ((state = 'broken') = (broken_reason IS NOT NULL))
);
CREATE INDEX discord_registrations_guild ON discord_registrations (guild_id);

-- What a world chose in a server, kept after unregistering for a later
-- registration in the same server, dropped for another (FR-032).
CREATE TABLE discord_world_memory (
    world_id     uuid PRIMARY KEY REFERENCES worlds (id) ON DELETE CASCADE,
    guild_id     text NOT NULL,
    post_choices jsonb NOT NULL,
    role_limits  jsonb NOT NULL DEFAULT '[]'::jsonb,
    role_loss    text NOT NULL DEFAULT 'tell' CHECK (role_loss IN ('tell', 'remove', 'nothing')),
    created_at   timestamptz NOT NULL DEFAULT now()
);

-- Discord roles whose holders may be invited, and what they join as (US5).
-- Never Game Master (FR-036).
CREATE TABLE discord_role_limits (
    world_id   uuid NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    role_id    text NOT NULL,
    grants     text NOT NULL CHECK (grants IN ('Player', 'TrustedPlayer')),
    self_join  boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (world_id, role_id)
);

-- An invite sent through Discord (US4): an invite of specs 017/027 for one
-- Discord member, burned in the joining transaction.
CREATE TABLE discord_invites (
    id               uuid PRIMARY KEY,
    world_id         uuid NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    discord_user_id  text NOT NULL,
    token_hash       bytea NOT NULL UNIQUE,
    offered_actor_id uuid REFERENCES world_actors (id) ON DELETE SET NULL,
    role             text NOT NULL CHECK (role IN ('Player', 'TrustedPlayer')),
    state            text NOT NULL DEFAULT 'sent'
        CHECK (state IN ('sent', 'undeliverable', 'used', 'revoked', 'expired')),
    expires_at       timestamptz NOT NULL,
    via_role_id      text,
    created_by       uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX discord_invites_world ON discord_invites (world_id);

-- What the companion asks (it writes these; the server decides them). The
-- interaction id makes a Discord retry the same request (FR-012). The
-- companion may set only the asking columns (role migration); the server
-- alone moves `state` and writes `outcome`. `deciding` is held while one
-- server decides it, so a request is decided once.
CREATE TABLE discord_requests (
    id              uuid PRIMARY KEY,
    interaction_id  text NOT NULL UNIQUE,
    kind            text NOT NULL,
    discord_user_id text NOT NULL,
    guild_id        text,
    channel_id      text,
    body            jsonb NOT NULL DEFAULT '{}'::jsonb,
    state           text NOT NULL DEFAULT 'pending'
        CHECK (state IN ('pending', 'deciding', 'done', 'refused')),
    outcome         jsonb,
    claimed_at      timestamptz,
    decided_at      timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CHECK ((state IN ('done', 'refused')) = (outcome IS NOT NULL AND decided_at IS NOT NULL))
);
CREATE INDEX discord_requests_open ON discord_requests (created_at)
    WHERE state IN ('pending', 'deciding');

-- What to post (the server writes these, rendered as a player of the world
-- sees it). `happening_key` makes each happening post at most once (FR-061);
-- `id` is the companion's cursor.
CREATE TABLE discord_posts (
    id                bigserial PRIMARY KEY,
    world_id          uuid NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    happening_key     text NOT NULL UNIQUE,
    kind              text NOT NULL CHECK (kind IN (
        'roll', 'session_started', 'session_ended', 'recap', 'joined', 'notice')),
    text              jsonb NOT NULL,
    posted_message_id text,
    created_at        timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX discord_posts_world ON discord_posts (world_id, id);

-- The companion's own state: one row, one companion per instance.
CREATE TABLE discord_companion_state (
    id               integer PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    last_seen_at     timestamptz,
    application_name text,
    guilds           jsonb NOT NULL DEFAULT '[]'::jsonb,
    post_cursor      bigint NOT NULL DEFAULT 0,
    errors           jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at       timestamptz NOT NULL DEFAULT now()
);

-- Where a roll was asked from (US7, FR-053). Existing rolls were the app's.
ALTER TABLE world_roll_records
    ADD COLUMN source text NOT NULL DEFAULT 'app'
        CHECK (source IN ('app', 'assistant', 'discord'));

-- What the companion may read of the registrations: which channel speaks for
-- which world, its state and what it posts. Not who registered it, nor the
-- role-loss choice.
CREATE VIEW discord_companion_view AS
    SELECT world_id, guild_id, channel_id, state, post_choices
    FROM discord_registrations;
