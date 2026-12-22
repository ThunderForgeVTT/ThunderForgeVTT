-- world_events.created_at is when the row was written, by the database's
-- clock, in UTC. It defaulted to NOW(), which is when the *transaction*
-- began: a transaction that ran past the delivery cursor's 2 s grace before
-- inserting stamped a row that looked settled on first sight, and the cursor
-- could pass it while a lower id was still uncommitted, losing that event.
-- clock_timestamp() is the time of the insert itself. The delivery poll reads
-- "now" from the same clock (crates/thunderforge-server/src/network/listener.rs).
ALTER TABLE world_events
    ALTER COLUMN created_at SET DEFAULT (clock_timestamp() AT TIME ZONE 'UTC');
