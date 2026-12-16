-- Spec 107 US2: what assistants wrote, tagged for transparency (FR-009,
-- FR-010), and how much they wrote (FR-042).

-- One row per piece of content an assistant ever wrote. There is no foreign
-- key to the content (it spans kinds); each kind's delete path calls
-- `provenance::forget`, and a test lists them.
CREATE TABLE content_ai_provenance (
    kind VARCHAR(32) NOT NULL CHECK (kind IN (
        'lore_entry', 'actor', 'item', 'ability', 'collection_entry',
        'objective', 'objective_task'
    )),
    content_id UUID NOT NULL,
    world_id UUID REFERENCES worlds(id) ON DELETE CASCADE,
    client_name VARCHAR(100) NOT NULL,
    -- Null once the account is gone: "a former member".
    assisted_for UUID REFERENCES users(id) ON DELETE SET NULL,
    last_client_name VARCHAR(100) NOT NULL,
    -- People who edited it afterwards, in order, distinct.
    edited_by UUID[] NOT NULL DEFAULT '{}',
    first_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_assisted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_human_edit_at TIMESTAMPTZ,
    PRIMARY KEY (kind, content_id)
);

CREATE INDEX idx_content_ai_provenance_world ON content_ai_provenance (world_id);

-- Append-only: every write an assistant made, with its size.
CREATE TABLE content_ai_writes (
    id BIGSERIAL PRIMARY KEY,
    kind VARCHAR(32) NOT NULL,
    content_id UUID NOT NULL,
    world_id UUID REFERENCES worlds(id) ON DELETE SET NULL,
    connection_id UUID REFERENCES assistant_connections(id) ON DELETE SET NULL,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    client_name VARCHAR(100) NOT NULL,
    tool VARCHAR(100) NOT NULL,
    bytes INTEGER NOT NULL CHECK (bytes >= 0),
    world_event_id BIGINT REFERENCES world_events(id) ON DELETE SET NULL,
    at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_content_ai_writes_user_at ON content_ai_writes (user_id, at);
CREATE INDEX idx_content_ai_writes_content ON content_ai_writes (kind, content_id);

-- What assistants wrote, per person, connection and calendar month (SC-010).
CREATE VIEW assistant_usage AS
SELECT
    user_id,
    connection_id,
    date_trunc('month', at) AS month,
    count(*) AS writes,
    sum(bytes)::BIGINT AS bytes
FROM content_ai_writes
GROUP BY user_id, connection_id, date_trunc('month', at);

-- A lore revision made by an assistant's write points at it (FR-010).
ALTER TABLE world_lore_revisions
    ADD COLUMN via_assistant_write_id BIGINT
        REFERENCES content_ai_writes(id) ON DELETE SET NULL;
