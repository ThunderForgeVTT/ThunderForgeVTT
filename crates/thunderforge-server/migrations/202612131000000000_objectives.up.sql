-- Spec 106: objectives the Game Master writes, with sub-tasks, shown to
-- players through spec 105's reveals, linked like lore, and logged.
--
-- An objective has no hidden flag: every objective is hidden from players
-- until a reveal shows it (FR-007). A sub-task marked hidden is seen only
-- through a reveal of its own (FR-009).

CREATE TABLE world_objectives (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK (length(btrim(title)) > 0),
    body TEXT NOT NULL DEFAULT '',
    giver_actor_id UUID REFERENCES world_actors(id) ON DELETE SET NULL,
    place_lore_entry_id UUID REFERENCES world_lore_entries(id) ON DELETE SET NULL,
    place_scene_id UUID REFERENCES scenes(scene_id) ON DELETE SET NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'active'
        CHECK (status IN ('active', 'completed', 'failed')),
    status_changed_at TIMESTAMPTZ,
    status_changed_by UUID REFERENCES users(id),
    tags TEXT[] NOT NULL DEFAULT '{}',
    position INT NOT NULL DEFAULT 0,
    created_by UUID NOT NULL REFERENCES users(id),
    updated_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT world_objectives_one_place
        CHECK (num_nonnulls(place_lore_entry_id, place_scene_id) <= 1)
);

CREATE INDEX world_objectives_world_position_idx ON world_objectives(world_id, position);
CREATE INDEX world_objectives_giver_idx ON world_objectives(giver_actor_id);
CREATE INDEX world_objectives_place_lore_idx ON world_objectives(place_lore_entry_id);
CREATE INDEX world_objectives_place_scene_idx ON world_objectives(place_scene_id);

CREATE TABLE world_objective_tasks (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    objective_id UUID NOT NULL REFERENCES world_objectives(id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK (length(btrim(title)) > 0),
    body TEXT NOT NULL DEFAULT '',
    optional BOOLEAN NOT NULL DEFAULT false,
    hidden BOOLEAN NOT NULL DEFAULT false,
    status VARCHAR(16) NOT NULL DEFAULT 'open'
        CHECK (status IN ('open', 'cleared', 'failed')),
    status_changed_at TIMESTAMPTZ,
    status_changed_by UUID REFERENCES users(id),
    position INT NOT NULL DEFAULT 0,
    created_by UUID NOT NULL REFERENCES users(id),
    updated_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX world_objective_tasks_objective_idx ON world_objective_tasks(objective_id, position);

-- Reveals: an objective, or one sub-task, may be shown.
ALTER TABLE world_reveals
    ADD COLUMN target_objective_id UUID REFERENCES world_objectives(id) ON DELETE CASCADE,
    ADD COLUMN target_objective_task_id UUID REFERENCES world_objective_tasks(id) ON DELETE CASCADE;

ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_target_kind_check;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_target_kind_check
    CHECK (target_kind IN ('actor', 'lore_entry', 'objective', 'objective_task'));

ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_one_target;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_one_target CHECK (
    num_nonnulls(target_actor_id, target_lore_entry_id, target_objective_id,
                 target_objective_task_id) = 1
    AND (target_kind <> 'actor' OR target_actor_id IS NOT NULL)
    AND (target_kind <> 'lore_entry' OR target_lore_entry_id IS NOT NULL)
    AND (target_kind <> 'objective' OR target_objective_id IS NOT NULL)
    AND (target_kind <> 'objective_task' OR target_objective_task_id IS NOT NULL)
);

ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_once;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_once UNIQUE NULLS NOT DISTINCT
    (target_kind, target_actor_id, target_lore_entry_id, target_objective_id,
     target_objective_task_id, to_actor_id);

CREATE INDEX world_reveals_target_objective_idx ON world_reveals(target_objective_id);
CREATE INDEX world_reveals_target_objective_task_idx ON world_reveals(target_objective_task_id);

-- Links: an objective's and a sub-task's text links like lore, and an
-- objective may be linked to.
ALTER TABLE world_lore_links
    ADD COLUMN source_objective_id UUID REFERENCES world_objectives(id) ON DELETE CASCADE,
    ADD COLUMN source_objective_task_id UUID REFERENCES world_objective_tasks(id) ON DELETE CASCADE,
    ADD COLUMN target_objective_id UUID REFERENCES world_objectives(id) ON DELETE SET NULL;

ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_one_source;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_one_source CHECK (
    num_nonnulls(source_lore_entry_id, source_actor_id, source_item_id, source_scene_id,
                 source_objective_id, source_objective_task_id) = 1
);

ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_target_kind_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_target_kind_check
    CHECK (target_kind IN ('lore_entry', 'actor', 'item', 'ability', 'scene', 'objective',
                           'unresolved'));

ALTER TABLE world_lore_links DROP CONSTRAINT world_lore_links_check;
ALTER TABLE world_lore_links ADD CONSTRAINT world_lore_links_check
    CHECK (num_nonnulls(target_lore_entry_id, target_actor_id, target_item_id,
                        target_ability_id, target_scene_id, target_objective_id) <= 1);

CREATE INDEX world_lore_links_source_objective_idx ON world_lore_links(source_objective_id);
CREATE INDEX world_lore_links_source_objective_task_idx ON world_lore_links(source_objective_task_id);
CREATE INDEX world_lore_links_target_objective_idx ON world_lore_links(target_objective_id);

-- The activity log (FR-026 to FR-030). Each row names the world event
-- recorded with it. Titles are snapshots, so a deleted objective's history
-- still reads. Nothing updates or deletes a row.
CREATE TABLE world_objective_log (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    world_event_id BIGINT REFERENCES world_events(id) ON DELETE SET NULL,
    action VARCHAR(24) NOT NULL CHECK (action IN (
        'written', 'shown', 'withdrawn', 'task_cleared', 'task_failed', 'task_reopened',
        'completed', 'failed', 'reopened', 'granted', 'revoked', 'deleted'
    )),
    objective_id UUID REFERENCES world_objectives(id) ON DELETE SET NULL,
    task_id UUID REFERENCES world_objective_tasks(id) ON DELETE SET NULL,
    objective_title TEXT NOT NULL,
    task_title TEXT,
    detail TEXT,
    actor_ids UUID[] NOT NULL DEFAULT '{}',
    to_party BOOLEAN NOT NULL DEFAULT false,
    created_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX world_objective_log_world_created_idx ON world_objective_log(world_id, created_at DESC);
CREATE INDEX world_objective_log_objective_idx ON world_objective_log(objective_id);
CREATE INDEX world_objective_log_actor_ids_idx ON world_objective_log USING GIN (actor_ids);
