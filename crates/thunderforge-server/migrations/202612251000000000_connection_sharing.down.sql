-- Spec 125: undo connection sharing.

DROP TRIGGER IF EXISTS world_members_end_shares ON world_members;
DROP FUNCTION IF EXISTS world_members_end_shares();
DROP TRIGGER IF EXISTS local_ai_keys_end_shares_deleted ON local_ai_keys;
DROP TRIGGER IF EXISTS local_ai_keys_end_shares_revoked ON local_ai_keys;
DROP FUNCTION IF EXISTS local_ai_keys_end_shares();
DROP FUNCTION IF EXISTS end_connection_share(UUID, TEXT);

DELETE FROM account_notices WHERE kind IN ('shared_request_waiting', 'share_stopped');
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
    'prompt_viewed'
));

-- Jobs in the new states or reasons move to ones the old lists hold.
UPDATE image_generation_jobs SET state = 'cancelled', reason_code = 'other'
 WHERE state IN ('declined', 'lapsed');
UPDATE image_generation_jobs SET reason_code = 'other'
 WHERE reason_code IN ('declined', 'lapsed', 'sharing_stopped');

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_reason_code_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_reason_code_check
    CHECK (reason_code IN (
        'generator_unreachable', 'workflow_refused', 'out_of_memory', 'bad_output',
        'unusable_picture', 'timeout', 'worker_silent', 'not_claimed', 'cancelled', 'other'));

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_state_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_state_check CHECK (state IN (
    'waiting', 'running', 'finished', 'accepted', 'discarded', 'expired',
    'failed', 'timed_out', 'cancelled', 'interrupted'));

DROP INDEX IF EXISTS image_generation_jobs_shared_request;
DROP INDEX IF EXISTS image_generation_jobs_queue;
ALTER TABLE image_generation_jobs
    DROP COLUMN IF EXISTS queued_at,
    DROP COLUMN IF EXISTS shared_by_name,
    DROP COLUMN IF EXISTS shared_request_id;

DROP TABLE IF EXISTS shared_requests;
DROP TABLE IF EXISTS connection_shares;

ALTER TABLE worlds DROP COLUMN IF EXISTS connection_sharing_allowed;
