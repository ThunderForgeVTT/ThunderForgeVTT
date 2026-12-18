DROP INDEX IF EXISTS instance_setting_changes_change_set_idx;
ALTER TABLE instance_setting_changes DROP COLUMN IF EXISTS change_set_id;
