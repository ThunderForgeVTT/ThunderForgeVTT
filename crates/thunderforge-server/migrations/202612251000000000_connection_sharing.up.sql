-- Spec 125 (data-model.md, research D4, D5, D18): sharing a connection with
-- a world. The image generator (a spec 112 local AI key) is the one kind
-- shared by this spec; the tables are the facility's, whatever the kind.

-- Whether members may share their connections with the world (FR-030).
ALTER TABLE worlds
    ADD COLUMN connection_sharing_allowed BOOLEAN NOT NULL DEFAULT TRUE;

-- A share of one connection with one world. Never deleted while its world
-- exists: ending sets `ended_at`.
CREATE TABLE connection_shares (
    id UUID PRIMARY KEY,
    -- The shareable kind (`local_ai`), checked against the registry in code,
    -- so a later kind needs no migration (D4).
    kind TEXT NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 40),
    -- The shared connection (for `local_ai`, a `local_ai_keys.id`). No
    -- foreign key: the kind's own trigger ends the share with it.
    connection_id UUID NOT NULL,
    world_id UUID NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    sharer_id UUID REFERENCES users (id) ON DELETE SET NULL,
    sharer_name TEXT NOT NULL,
    run_mode TEXT NOT NULL CHECK (run_mode IN ('at_once', 'waits_for_approval')),
    daily_cap INTEGER CHECK (daily_cap BETWEEN 1 AND 200),
    targets TEXT NOT NULL CHECK (targets IN ('own_characters', 'what_they_may_change')),
    sharer_first BOOLEAN NOT NULL DEFAULT TRUE,
    paused_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at TIMESTAMPTZ,
    ended_reason TEXT CHECK (ended_reason IN (
        'stopped', 'stopped_by_gm', 'sharing_turned_off', 'connection_revoked', 'sharer_left')),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL,
    -- A live share always has its sharer (D5): a path that deletes an
    -- account without ending its shares fails instead of leaving one behind.
    CONSTRAINT connection_shares_live_sharer CHECK (ended_at IS NOT NULL OR sharer_id IS NOT NULL),
    CONSTRAINT connection_shares_ended CHECK ((ended_at IS NULL) = (ended_reason IS NULL))
);

-- One live share of a connection per world.
CREATE UNIQUE INDEX connection_shares_one_live
    ON connection_shares (kind, connection_id, world_id) WHERE ended_at IS NULL;
CREATE INDEX connection_shares_world_live
    ON connection_shares (world_id) WHERE ended_at IS NULL;
-- The claim's join.
CREATE INDEX connection_shares_connection_live
    ON connection_shares (connection_id) WHERE ended_at IS NULL;
CREATE INDEX connection_shares_sharer ON connection_shares (sharer_id);

-- One row per request admitted through a share (D4, D6).
CREATE TABLE shared_requests (
    id UUID PRIMARY KEY,
    share_id UUID NOT NULL REFERENCES connection_shares (id) ON DELETE CASCADE,
    world_id UUID NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    asker_id UUID REFERENCES users (id) ON DELETE SET NULL,
    asker_name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 40),
    -- The kind's own record (for `local_ai`, the `image_generation_jobs.id`).
    subject_id UUID NOT NULL,
    approval TEXT NOT NULL CHECK (approval IN (
        'not_needed', 'awaiting', 'approved', 'declined', 'lapsed', 'stopped')),
    decided_at TIMESTAMPTZ,
    decline_reason TEXT CHECK (char_length(decline_reason) <= 300),
    -- False once declined, lapsed, stopped, failed or interrupted: the
    -- share's daily cap reads it (D9).
    counts BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL
);

CREATE INDEX shared_requests_cap ON shared_requests (share_id, asker_id, created_at);
CREATE INDEX shared_requests_awaiting ON shared_requests (share_id) WHERE approval = 'awaiting';
CREATE UNIQUE INDEX shared_requests_subject ON shared_requests (kind, subject_id);

-- The job side (D1, D7, D8, D12).
ALTER TABLE image_generation_jobs
    -- NO ACTION: a world's cascade deletes both in one statement, and
    -- nothing else can orphan a shared job into an "own" job (D1).
    ADD COLUMN shared_request_id UUID REFERENCES shared_requests (id) ON DELETE NO ACTION,
    ADD COLUMN shared_by_name TEXT,
    ADD COLUMN queued_at TIMESTAMPTZ NOT NULL DEFAULT now();

UPDATE image_generation_jobs SET queued_at = created_at;

CREATE INDEX image_generation_jobs_queue
    ON image_generation_jobs (state, queued_at) WHERE state = 'waiting';
CREATE INDEX image_generation_jobs_shared_request
    ON image_generation_jobs (shared_request_id) WHERE shared_request_id IS NOT NULL;

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_state_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_state_check CHECK (state IN (
    'waiting', 'running', 'finished', 'accepted', 'discarded', 'expired',
    'failed', 'timed_out', 'cancelled', 'interrupted', 'declined', 'lapsed'));

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_reason_code_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_reason_code_check
    CHECK (reason_code IN (
        'generator_unreachable', 'workflow_refused', 'out_of_memory', 'bad_output',
        'unusable_picture', 'timeout', 'worker_silent', 'not_claimed', 'cancelled', 'other',
        'declined', 'lapsed', 'sharing_stopped'));

-- The sharer is told (D16).
ALTER TABLE account_notices DROP CONSTRAINT account_notices_kind_check;
ALTER TABLE account_notices ADD CONSTRAINT account_notices_kind_check CHECK (kind IN (
    'strike_recorded',
    'publishing_suspended',
    'account_disabled',
    'appeal_resolved',
    'account_restored',
    'actor_rescued',
    'share_taken_down',
    'adopted_copy_disabled',
    'adopted_copy_restored',
    'prompt_viewed',
    'shared_request_waiting',
    'share_stopped'
));

-- Ending a share (D5): one function, called by the triggers below and by
-- `sharing::end`. Queued jobs end `interrupted` / `sharing_stopped`,
-- requests awaiting approval end `stopped`; running jobs are left to
-- finish (the claim no longer takes new ones). Returns the jobs it ended.
CREATE OR REPLACE FUNCTION end_connection_share(share UUID, reason TEXT)
RETURNS SETOF UUID AS $$
BEGIN
    UPDATE connection_shares
       SET ended_at = now(), ended_reason = reason, updated_at = now()
     WHERE id = share AND ended_at IS NULL;
    IF NOT FOUND THEN
        RETURN;
    END IF;
    UPDATE shared_requests
       SET approval = 'stopped', counts = false, decided_at = now()
     WHERE share_id = share AND approval = 'awaiting';
    UPDATE shared_requests r
       SET counts = false
      FROM image_generation_jobs j
     WHERE r.share_id = share AND j.shared_request_id = r.id AND j.state = 'waiting';
    RETURN QUERY
    UPDATE image_generation_jobs j
       SET state = 'interrupted', reason_code = 'sharing_stopped',
           reason_message = 'Sharing of this generator stopped before it got to your picture.',
           counts_against_limit = false, finished_at = now(), updated_at = now()
      FROM shared_requests r
     WHERE r.share_id = share AND j.shared_request_id = r.id AND j.state = 'waiting'
    RETURNING j.id;
END;
$$ LANGUAGE plpgsql;

-- A key revoked (by its owner, by spec 124's disabling) or deleted (with
-- its account) ends every live share of it.
CREATE OR REPLACE FUNCTION local_ai_keys_end_shares()
RETURNS TRIGGER AS $$
DECLARE
    s UUID;
BEGIN
    FOR s IN SELECT id FROM connection_shares
              WHERE kind = 'local_ai' AND connection_id = OLD.id AND ended_at IS NULL
    LOOP
        PERFORM end_connection_share(s, 'connection_revoked');
    END LOOP;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER local_ai_keys_end_shares_revoked
AFTER UPDATE OF revoked_at ON local_ai_keys
FOR EACH ROW
WHEN (OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL)
EXECUTE FUNCTION local_ai_keys_end_shares();

CREATE TRIGGER local_ai_keys_end_shares_deleted
AFTER DELETE ON local_ai_keys
FOR EACH ROW
EXECUTE FUNCTION local_ai_keys_end_shares();

-- A sharer who leaves the world, or is removed from it, or whose account
-- goes, stops sharing with it.
CREATE OR REPLACE FUNCTION world_members_end_shares()
RETURNS TRIGGER AS $$
DECLARE
    s UUID;
BEGIN
    FOR s IN SELECT id FROM connection_shares
              WHERE world_id = OLD.world_id AND sharer_id = OLD.user_id AND ended_at IS NULL
    LOOP
        PERFORM end_connection_share(s, 'sharer_left');
    END LOOP;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER world_members_end_shares
AFTER DELETE ON world_members
FOR EACH ROW
EXECUTE FUNCTION world_members_end_shares();
