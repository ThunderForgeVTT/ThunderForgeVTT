-- Spec 107 T050: content that goes takes its AI-assisted tag with it.
--
-- The tag spans kinds, so no foreign key can cascade it. A trigger on each
-- kind's table does, whatever deletes the row: its own mutation, a world's
-- deletion cascading through it, an account's deletion, or a path written
-- later. The writes in `content_ai_writes` stay, as the measure of what was
-- written.
CREATE FUNCTION forget_ai_provenance() RETURNS trigger AS $$
BEGIN
    DELETE FROM content_ai_provenance
    WHERE kind = TG_ARGV[0] AND content_id = OLD.id;
    RETURN OLD;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER world_lore_entries_forget_ai_provenance
    AFTER DELETE ON world_lore_entries
    FOR EACH ROW EXECUTE FUNCTION forget_ai_provenance('lore_entry');
CREATE TRIGGER world_actors_forget_ai_provenance
    AFTER DELETE ON world_actors
    FOR EACH ROW EXECUTE FUNCTION forget_ai_provenance('actor');
CREATE TRIGGER world_items_forget_ai_provenance
    AFTER DELETE ON world_items
    FOR EACH ROW EXECUTE FUNCTION forget_ai_provenance('item');
CREATE TRIGGER world_abilities_forget_ai_provenance
    AFTER DELETE ON world_abilities
    FOR EACH ROW EXECUTE FUNCTION forget_ai_provenance('ability');
CREATE TRIGGER compendium_entries_forget_ai_provenance
    AFTER DELETE ON compendium_entries
    FOR EACH ROW EXECUTE FUNCTION forget_ai_provenance('collection_entry');
CREATE TRIGGER world_objectives_forget_ai_provenance
    AFTER DELETE ON world_objectives
    FOR EACH ROW EXECUTE FUNCTION forget_ai_provenance('objective');
CREATE TRIGGER world_objective_tasks_forget_ai_provenance
    AFTER DELETE ON world_objective_tasks
    FOR EACH ROW EXECUTE FUNCTION forget_ai_provenance('objective_task');
