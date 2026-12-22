DELETE FROM world_offers WHERE kind IN ('condition', 'condition_end', 'effect_end');
DROP INDEX IF EXISTS world_offers_effect_idx;
DROP INDEX IF EXISTS world_offers_save_idx;
ALTER TABLE world_offers
    DROP CONSTRAINT world_offers_condition_named,
    DROP COLUMN level,
    DROP COLUMN condition_id,
    DROP COLUMN effect_id,
    DROP COLUMN save_id,
    DROP COLUMN parts,
    DROP COLUMN rolled_amount;
ALTER TABLE world_offers DROP CONSTRAINT world_offers_kind_check;
ALTER TABLE world_offers ADD CONSTRAINT world_offers_kind_check
    CHECK (kind IN ('damage', 'healing'));

UPDATE world_attacks SET outcome = 'hit' WHERE outcome = 'critical';
ALTER TABLE world_attacks DROP CONSTRAINT world_attacks_outcome_check;
ALTER TABLE world_attacks ADD CONSTRAINT world_attacks_outcome_check
    CHECK (outcome IN ('hit', 'miss', 'no_defence', 'no_target'));

DROP TABLE world_saves;
DROP TABLE world_active_effects;

ALTER TABLE worlds DROP COLUMN critical_damage;
ALTER TABLE worlds DROP COLUMN players_roll_saves;
