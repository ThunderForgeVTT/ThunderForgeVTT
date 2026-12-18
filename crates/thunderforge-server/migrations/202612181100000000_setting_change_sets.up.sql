-- Spec 115 (FR-021, research R5): a guided setup's values are applied as one
-- change set. Every record one Apply wrote shares this id, so the history can
-- say "these changed together". A one-key write has none.
ALTER TABLE instance_setting_changes ADD COLUMN change_set_id UUID;

CREATE INDEX instance_setting_changes_change_set_idx
    ON instance_setting_changes (change_set_id)
    WHERE change_set_id IS NOT NULL;
