-- Spec 117 US4: a one-fetch link to a generated picture waiting to be used,
-- for the person who asked for it (research R10). The secret in the URL is
-- kept only as its hash, as upload tickets keep theirs (spec 110).
CREATE TABLE image_candidate_links (
    id UUID PRIMARY KEY,
    token_hash BYTEA NOT NULL UNIQUE,
    job_id UUID NOT NULL REFERENCES image_generation_jobs(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    connection_id UUID REFERENCES assistant_connections(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL
);
CREATE INDEX image_candidate_links_job ON image_candidate_links (job_id);
