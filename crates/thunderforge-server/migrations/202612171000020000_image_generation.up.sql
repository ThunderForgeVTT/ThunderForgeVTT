-- Spec 112: pictures made on a person's own GPU by their local AI suite.
--
-- A worker key lets one person's worker take that person's jobs and
-- nothing else. The secret (`tfai_...`) is shown once; the row keeps its
-- SHA-256 hash. "Connected" is `last_seen_at` within 45 seconds.
CREATE TABLE local_ai_keys (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    token_hash BYTEA NOT NULL UNIQUE,
    reported_model_label TEXT,
    reported_workflow_fingerprint TEXT,
    reported_version TEXT,
    reported_capabilities TEXT[] NOT NULL DEFAULT '{}',
    capacity SMALLINT NOT NULL DEFAULT 1 CHECK (capacity BETWEEN 1 AND 4),
    last_seen_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL
);

-- A name is unique among a person's unrevoked keys.
CREATE UNIQUE INDEX local_ai_keys_live_name
    ON local_ai_keys (user_id, lower(name)) WHERE revoked_at IS NULL;

-- One row per admitted request: the job while it runs, the candidate while
-- it waits to be accepted, and the image's provenance once it is. Refusals
-- write nothing.
CREATE TABLE image_generation_jobs (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    target_kind TEXT NOT NULL CHECK (target_kind IN ('lore_entry', 'actor', 'world', 'scene')),
    -- No foreign key: four tables, as spec 111's tickets. Re-checked at accept.
    target_id UUID NOT NULL,
    target_role TEXT,
    requested_by UUID REFERENCES users (id) ON DELETE SET NULL,
    requested_by_name TEXT NOT NULL,
    connection_id UUID,
    assistant_client TEXT,
    prompt TEXT NOT NULL CHECK (char_length(prompt) BETWEEN 1 AND 2000),
    negative_prompt TEXT NOT NULL DEFAULT '' CHECK (char_length(negative_prompt) <= 1000),
    shape TEXT NOT NULL CHECK (shape IN ('square', 'portrait', 'landscape', 'wide')),
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    seed_requested BIGINT,
    seed_used BIGINT,
    local_ai_key_id UUID REFERENCES local_ai_keys (id) ON DELETE SET NULL,
    worker_name TEXT,
    model_label TEXT,
    workflow_fingerprint TEXT,
    state TEXT NOT NULL CHECK (state IN (
        'waiting', 'running', 'finished', 'accepted', 'discarded', 'expired',
        'failed', 'timed_out', 'cancelled', 'interrupted')),
    stage TEXT,
    cancel_requested BOOLEAN NOT NULL DEFAULT FALSE,
    reason_code TEXT CHECK (reason_code IN (
        'generator_unreachable', 'workflow_refused', 'out_of_memory', 'bad_output',
        'unusable_picture', 'timeout', 'worker_silent', 'not_claimed', 'cancelled', 'other')),
    reason_message TEXT,
    heartbeat_at TIMESTAMPTZ,
    deadline_at TIMESTAMPTZ NOT NULL,
    counts_against_limit BOOLEAN NOT NULL DEFAULT TRUE,
    candidate_key TEXT,
    candidate_content_type TEXT,
    candidate_byte_size INTEGER,
    candidate_expires_at TIMESTAMPTZ,
    asset_kind TEXT CHECK (asset_kind IN ('lore_image', 'actor_image', 'world_image', 'canvas_image')),
    asset_id UUID,
    copied_from UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    claimed_at TIMESTAMPTZ,
    finished_at TIMESTAMPTZ,
    accepted_at TIMESTAMPTZ,
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT image_generation_jobs_role CHECK (
        (target_kind = 'actor' AND target_role IN ('portrait', 'token'))
        OR (target_kind = 'world' AND target_role IN ('icon', 'header', 'background', 'map'))
        OR (target_kind = 'lore_entry' AND (target_role IS NULL OR target_role IN ('cover', 'lead')))
        OR (target_kind = 'scene' AND (target_role IS NULL OR target_role = 'background'))
    ),
    CONSTRAINT image_generation_jobs_asset CHECK ((asset_kind IS NULL) = (asset_id IS NULL))
);

CREATE INDEX image_generation_jobs_requester ON image_generation_jobs (requested_by, created_at);
CREATE INDEX image_generation_jobs_created ON image_generation_jobs (created_at);
CREATE INDEX image_generation_jobs_in_flight
    ON image_generation_jobs (requested_by, state) WHERE state IN ('waiting', 'running');
CREATE INDEX image_generation_jobs_running_key
    ON image_generation_jobs (local_ai_key_id) WHERE state = 'running';
CREATE INDEX image_generation_jobs_candidates
    ON image_generation_jobs (candidate_expires_at) WHERE state = 'finished';
-- Not unique: stored images are deduplicated by content, so two jobs that
-- made the same bytes, or a world copy's records, name one asset.
CREATE INDEX image_generation_jobs_asset
    ON image_generation_jobs (asset_kind, asset_id) WHERE asset_id IS NOT NULL;

-- A claim issues a `generation` ticket: the worker returns the picture
-- through spec 111's route, and it is stored as the job's candidate.
ALTER TABLE image_upload_tickets DROP CONSTRAINT image_upload_tickets_target_kind_check;
ALTER TABLE image_upload_tickets ADD CONSTRAINT image_upload_tickets_target_kind_check
    CHECK (target_kind IN ('lore', 'actor', 'world', 'scene', 'generation'));
