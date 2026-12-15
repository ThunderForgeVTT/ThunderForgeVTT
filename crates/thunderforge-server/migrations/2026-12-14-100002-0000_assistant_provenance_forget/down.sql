DROP TRIGGER IF EXISTS world_objective_tasks_forget_ai_provenance ON world_objective_tasks;
DROP TRIGGER IF EXISTS world_objectives_forget_ai_provenance ON world_objectives;
DROP TRIGGER IF EXISTS compendium_entries_forget_ai_provenance ON compendium_entries;
DROP TRIGGER IF EXISTS world_abilities_forget_ai_provenance ON world_abilities;
DROP TRIGGER IF EXISTS world_items_forget_ai_provenance ON world_items;
DROP TRIGGER IF EXISTS world_actors_forget_ai_provenance ON world_actors;
DROP TRIGGER IF EXISTS world_lore_entries_forget_ai_provenance ON world_lore_entries;
DROP FUNCTION IF EXISTS forget_ai_provenance();
