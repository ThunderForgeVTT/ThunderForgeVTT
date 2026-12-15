-- Spec 107 US5 (R14): a link an assistant hands its person, into the book
-- import in their browser. It works for that person only, once, for 30
-- minutes, and records the book it led to so its bytes count in that
-- connection's usage (R12).
CREATE TABLE assistant_import_links (
    token_hash BYTEA PRIMARY KEY,
    connection_id UUID NOT NULL REFERENCES assistant_connections (id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    world_id UUID NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ,
    compendium_id UUID REFERENCES compendiums (id) ON DELETE SET NULL,
    -- The imported book's size, measured when it is recorded.
    bytes BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX assistant_import_links_connection ON assistant_import_links (connection_id);
