-- Reverses 2026-12-13-100001-0000_rewards. What was granted stays on the
-- characters; the record of it goes.
ALTER TABLE world_objective_log DROP COLUMN IF EXISTS grant_id;
DROP TABLE IF EXISTS world_inventory_movements;
DROP TABLE IF EXISTS world_reward_receipts;
DROP TABLE IF EXISTS world_reward_grants;
DROP TABLE IF EXISTS world_objective_rewards;
