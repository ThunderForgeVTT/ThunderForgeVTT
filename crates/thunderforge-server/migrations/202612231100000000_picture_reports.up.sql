-- Spec 124 US5 (research R3, data-model.md): reports about a generated
-- picture. The only door through which an administrator reads a picture's
-- prompt: from an open report, each reading recorded here and told to the
-- person who asked for the picture.
--
-- Their own tables, not rows in `content_moderation_actions`: that is the
-- spec 015 DMCA log (claimant, statements, signature; a strike ledger reads
-- it), and a report has a reporter and a reason instead.

-- The case. No foreign keys to the job or the world: like moderation
-- history, a report outlives what it was about.
CREATE TABLE picture_reports (
    id UUID PRIMARY KEY,
    job_id UUID NOT NULL,
    world_id UUID NOT NULL,
    opened_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    closed_at TIMESTAMPTZ,
    closed_by UUID
);

-- One open report per picture: a further report joins it.
CREATE UNIQUE INDEX picture_reports_one_open
    ON picture_reports (job_id) WHERE closed_at IS NULL;
CREATE INDEX picture_reports_open_idx
    ON picture_reports (opened_at) WHERE closed_at IS NULL;

-- The case's log, append-only.
CREATE TABLE picture_report_events (
    id UUID PRIMARY KEY,
    report_id UUID NOT NULL REFERENCES picture_reports (id) ON DELETE CASCADE,
    action TEXT NOT NULL CHECK (action IN ('reported', 'prompt_viewed', 'closed')),
    -- Who: the reporter, or the administrator. No foreign key, as for
    -- moderation rows: the log survives the account.
    actor_id UUID,
    reason TEXT CHECK (
        (action = 'reported' AND reason IS NOT NULL AND char_length(reason) BETWEEN 1 AND 1000)
        OR (action <> 'reported' AND reason IS NULL)
    ),
    at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX picture_report_events_report_idx ON picture_report_events (report_id, at);

-- The person who asked for the picture is told its description was read.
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
