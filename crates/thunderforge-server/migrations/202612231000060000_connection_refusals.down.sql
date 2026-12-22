DROP TRIGGER IF EXISTS assistant_connection_world_removed_notify ON assistant_connection_worlds;
DROP TRIGGER IF EXISTS assistant_connection_deleted_notify ON assistant_connections;
DROP TRIGGER IF EXISTS assistant_connection_revoked_notify ON assistant_connections;
DROP FUNCTION IF EXISTS notify_assistant_connection_ended();
DROP TABLE IF EXISTS connection_refusals;
