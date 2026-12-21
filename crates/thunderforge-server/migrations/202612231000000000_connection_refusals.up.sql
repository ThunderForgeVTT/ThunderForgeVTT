-- Spec 124 (research R5, data-model.md): one row per refused request for a
-- person's connection, or for something belonging to one, that the caller
-- does not own. Who asked, which kind and path, when. Never the target id:
-- the table must not become a map of who has what connected.
CREATE TABLE connection_refusals (
    id UUID PRIMARY KEY,
    -- Null when the caller is no one (a worker key that names nobody).
    user_id UUID REFERENCES users (id) ON DELETE SET NULL,
    kind TEXT NOT NULL CHECK (kind IN ('assistant', 'local_ai', 'dndbeyond', 'discord')),
    -- A fixed path name from code (`graphql.imageGenerationJob`,
    -- `worker.progress`, ...), never text from the request.
    path TEXT NOT NULL CHECK (char_length(path) BETWEEN 1 AND 80),
    at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The rate limit: one person's refusals in the last ten minutes.
CREATE INDEX connection_refusals_user_at ON connection_refusals (user_id, at);
-- The 90-day sweep.
CREATE INDEX connection_refusals_at ON connection_refusals (at);

-- Spec 124 (research R1): an assistant connection that ends, loses a world
-- or is deleted (with its account) is announced on
-- `assistant_connection_ended`, payload the connection id, so every server
-- process forgets its cached grant at once. Sent at commit, so a process
-- never reloads a grant the ending has not yet committed. The server's one
-- wake listener hears it (AGENTS.md: one LISTEN connection per process).
CREATE OR REPLACE FUNCTION notify_assistant_connection_ended()
RETURNS TRIGGER AS $$
BEGIN
    IF TG_TABLE_NAME = 'assistant_connection_worlds' THEN
        PERFORM pg_notify('assistant_connection_ended', OLD.connection_id::text);
    ELSE
        PERFORM pg_notify('assistant_connection_ended', COALESCE(NEW.id, OLD.id)::text);
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER assistant_connection_revoked_notify
AFTER UPDATE OF revoked_at ON assistant_connections
FOR EACH ROW
WHEN (OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL)
EXECUTE FUNCTION notify_assistant_connection_ended();

CREATE TRIGGER assistant_connection_deleted_notify
AFTER DELETE ON assistant_connections
FOR EACH ROW
EXECUTE FUNCTION notify_assistant_connection_ended();

CREATE TRIGGER assistant_connection_world_removed_notify
AFTER DELETE ON assistant_connection_worlds
FOR EACH ROW
EXECUTE FUNCTION notify_assistant_connection_ended();
