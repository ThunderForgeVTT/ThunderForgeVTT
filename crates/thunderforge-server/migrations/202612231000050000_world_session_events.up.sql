-- Spec 123 (research D7): whether a world's session is under way is read from
-- its latest SESSION_STARTED (48) or SESSION_ENDED (49) event. world_events
-- has no index by world, so the read gets one of its own, holding only those
-- two codes.
CREATE INDEX world_events_session_changes ON world_events (world_id, id)
    WHERE event_code IN (48, 49);
