-- Spec 107: AI assistants through MCP. Clients that registered, a person's
-- consent, the connections it makes, their tokens and calls, and each
-- world's assistant capabilities (data-model.md). Tokens and codes are
-- stored only as SHA-256 hashes.

CREATE TABLE assistant_clients (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    client_id TEXT NOT NULL UNIQUE,
    client_name VARCHAR(100) NOT NULL,
    redirect_uris TEXT[] NOT NULL,
    registration VARCHAR(24) NOT NULL
        CHECK (registration IN ('dynamic', 'metadata_document')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE assistant_consent_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    client_id UUID NOT NULL REFERENCES assistant_clients(id) ON DELETE CASCADE,
    redirect_uri TEXT NOT NULL,
    state TEXT,
    code_challenge TEXT NOT NULL,
    requested_scopes TEXT[] NOT NULL,
    user_id UUID REFERENCES users(id) ON DELETE CASCADE,
    decided_at TIMESTAMPTZ,
    outcome VARCHAR(16) CHECK (outcome IN ('granted', 'declined', 'expired')),
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE assistant_connections (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    client_id UUID NOT NULL REFERENCES assistant_clients(id) ON DELETE CASCADE,
    client_name VARCHAR(100) NOT NULL,
    scopes TEXT[] NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at TIMESTAMPTZ,
    revoked_reason VARCHAR(32) CHECK (revoked_reason IN (
        'person', 'signed_out_everywhere', 'password_changed', 'suspended',
        'idle', 'reuse_detected', 'operator_off'
    )),
    created_by UUID NOT NULL REFERENCES users(id),
    updated_by UUID NOT NULL REFERENCES users(id),
    CONSTRAINT assistant_connections_revoked_reason
        CHECK ((revoked_at IS NULL) = (revoked_reason IS NULL))
);
CREATE INDEX assistant_connections_user_idx
    ON assistant_connections (user_id) WHERE revoked_at IS NULL;

CREATE TABLE assistant_connection_worlds (
    connection_id UUID NOT NULL REFERENCES assistant_connections(id) ON DELETE CASCADE,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    perspective VARCHAR(16) NOT NULL
        CHECK (perspective IN ('game_master', 'character')),
    actor_id UUID REFERENCES world_actors(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (connection_id, world_id),
    CONSTRAINT assistant_connection_worlds_actor
        CHECK ((perspective = 'character') = (actor_id IS NOT NULL))
);
CREATE INDEX assistant_connection_worlds_world_idx
    ON assistant_connection_worlds (world_id);

CREATE TABLE assistant_auth_codes (
    code_hash BYTEA PRIMARY KEY,
    connection_id UUID NOT NULL REFERENCES assistant_connections(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE assistant_tokens (
    token_hash BYTEA PRIMARY KEY,
    connection_id UUID NOT NULL REFERENCES assistant_connections(id) ON DELETE CASCADE,
    kind VARCHAR(8) NOT NULL CHECK (kind IN ('access', 'refresh')),
    expires_at TIMESTAMPTZ,
    replaced_by BYTEA,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- An access token always ends; a refresh token lives with its connection.
    CONSTRAINT assistant_tokens_access_expires
        CHECK (kind = 'refresh' OR expires_at IS NOT NULL)
);
CREATE INDEX assistant_tokens_connection_idx ON assistant_tokens (connection_id);

CREATE TABLE assistant_calls (
    id BIGSERIAL PRIMARY KEY,
    connection_id UUID NOT NULL REFERENCES assistant_connections(id) ON DELETE CASCADE,
    tool TEXT NOT NULL,
    outcome VARCHAR(16) NOT NULL
        CHECK (outcome IN ('ok', 'refused', 'error', 'rate_limited')),
    duration_ms INT NOT NULL,
    bytes_in INT NOT NULL,
    bytes_out INT NOT NULL,
    at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX assistant_calls_connection_at_idx
    ON assistant_calls (connection_id, at DESC);

-- No row means the defaults (FR-027): players off, Game Masters on, a Game
-- Master's character connection reading only.
CREATE TABLE world_assistant_capabilities (
    world_id UUID PRIMARY KEY REFERENCES worlds(id) ON DELETE CASCADE,
    players_connect BOOLEAN NOT NULL DEFAULT false,
    players_write BOOLEAN NOT NULL DEFAULT false,
    game_masters_connect BOOLEAN NOT NULL DEFAULT true,
    gm_character_write BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by UUID NOT NULL REFERENCES users(id),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
