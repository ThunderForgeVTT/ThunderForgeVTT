-- Spec 118: bringing a character in from its D&D Beyond link
-- (data-model.md). The username, a write-only session under row-level
-- security, the import jobs, the actor's link, and where an import came from.

-- The account's D&D Beyond username (FR-001 to FR-005). Personal data, the
-- person's own; it goes with the account.
CREATE TABLE dndbeyond_connections (
    user_id    uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    username   varchar(64) NOT NULL CHECK (username ~ '^[A-Za-z0-9_.-]{1,64}$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- Credentials a person brings for another service (FR-110 to FR-124, ADR-125
-- section 3). Sealed by the application through its SecretSealer port, never
-- by the database: `sealed` is one self-describing blob (the wrapped data key
-- and the ciphertext), bound to this table, the kind and the owner. `hint` is
-- a masked hint of at most the last 4 characters. Readable only by a
-- transaction that set app.current_user_id.
CREATE TABLE user_credentials (
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind         varchar(32) NOT NULL CHECK (kind IN ('dndbeyond_session')),
    sealed       bytea NOT NULL,
    hint         varchar(16) NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz,
    refused_at   timestamptz,
    PRIMARY KEY (user_id, kind)
);

-- FORCE because the serving role owns its tables (ADR-125 section 4). A
-- superuser or BYPASSRLS role still skips this; the server warns at start-up
-- when it connects as one.
ALTER TABLE user_credentials ENABLE ROW LEVEL SECURITY;
ALTER TABLE user_credentials FORCE ROW LEVEL SECURITY;

-- On a pooled connection that once set it, the unset value reads as '' rather
-- than NULL; nullif makes that "nobody" (no rows) instead of a cast error.
CREATE POLICY user_credentials_own ON user_credentials
    USING (user_id = nullif(current_setting('app.current_user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.current_user_id', true), '')::uuid);

-- One link import or resync (FR-040 to FR-046).
CREATE TABLE dndbeyond_import_jobs (
    id                      uuid PRIMARY KEY,
    user_id                 uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    world_id                uuid NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    actor_id                uuid REFERENCES world_actors (id) ON DELETE CASCADE,
    new_actor_label         varchar(200),
    character_id            bigint NOT NULL,
    sheet_owner             varchar(64) NOT NULL,
    assistant_connection_id uuid REFERENCES assistant_connections (id) ON DELETE SET NULL,
    assistant_client        varchar(120),
    state                   varchar(24) NOT NULL DEFAULT 'queued' CHECK (state IN (
        'queued', 'downloading', 'parsing', 'ready_for_review', 'importing',
        'done', 'failed', 'cancelled', 'expired')),
    reason_code             varchar(48),
    reason_message          text,
    -- The downloaded sheet while it waits for review; cleared when the job ends.
    pdf                     bytea,
    file_sha256             char(64),
    reading                 jsonb,
    plan_hash               char(64),
    apply_input             jsonb,
    import_id               uuid REFERENCES actor_imports (id) ON DELETE SET NULL,
    used_session            boolean NOT NULL DEFAULT false,
    claimed_at              timestamptz,
    heartbeat_at            timestamptz,
    created_at              timestamptz NOT NULL DEFAULT now(),
    updated_at              timestamptz NOT NULL DEFAULT now(),
    state_at                timestamptz NOT NULL DEFAULT now(),
    review_expires_at       timestamptz,
    finished_at             timestamptz,
    CHECK (actor_id IS NOT NULL OR new_actor_label IS NOT NULL)
);
CREATE INDEX dndbeyond_import_jobs_claim ON dndbeyond_import_jobs (state, created_at);
CREATE INDEX dndbeyond_import_jobs_user ON dndbeyond_import_jobs (user_id, state);
CREATE INDEX dndbeyond_import_jobs_actor ON dndbeyond_import_jobs (actor_id);

-- The actor's D&D Beyond character (FR-100). A link, not a secret.
ALTER TABLE world_actors ADD COLUMN dndbeyond_link varchar(80)
    CHECK (dndbeyond_link ~ '^https://www\.dndbeyond\.com/characters/[0-9]{1,12}$');

-- Where an import came from, and whether an assistant applied it.
ALTER TABLE actor_imports
    ADD COLUMN source varchar(16) NOT NULL DEFAULT 'file' CHECK (source IN ('file', 'dndbeyond')),
    ADD COLUMN dndbeyond_character_id bigint,
    ADD COLUMN assistant_connection_id uuid REFERENCES assistant_connections (id) ON DELETE SET NULL,
    ADD COLUMN assistant_client varchar(120);

-- An assistant's link into a sheet import on one actor (FR-053).
ALTER TABLE assistant_import_links
    ADD COLUMN kind varchar(8) NOT NULL DEFAULT 'book' CHECK (kind IN ('book', 'sheet')),
    ADD COLUMN actor_id uuid REFERENCES world_actors (id) ON DELETE CASCADE,
    ADD CONSTRAINT assistant_import_links_sheet_actor CHECK (kind <> 'sheet' OR actor_id IS NOT NULL);
