-- Spec 108 US4: secrets inside an entry, shown as entries are (R3).
ALTER TABLE world_reveals ADD COLUMN target_secret_key TEXT
    CHECK (target_secret_key IS NULL OR char_length(target_secret_key) BETWEEN 1 AND 32);

ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_target_kind_check;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_target_kind_check
    CHECK (target_kind IN ('actor', 'lore_entry', 'objective', 'objective_task', 'lore_secret'));

ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_one_target;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_one_target CHECK (
    num_nonnulls(target_actor_id, target_lore_entry_id, target_objective_id,
                 target_objective_task_id) = 1
    AND (target_kind <> 'actor' OR target_actor_id IS NOT NULL)
    AND (target_kind <> 'lore_entry' OR target_lore_entry_id IS NOT NULL)
    AND (target_kind <> 'objective' OR target_objective_id IS NOT NULL)
    AND (target_kind <> 'objective_task' OR target_objective_task_id IS NOT NULL)
    AND (target_kind <> 'lore_secret'
         OR (target_lore_entry_id IS NOT NULL AND target_secret_key IS NOT NULL))
    AND (target_kind = 'lore_secret' OR target_secret_key IS NULL)
);

ALTER TABLE world_reveals DROP CONSTRAINT world_reveals_once;
ALTER TABLE world_reveals ADD CONSTRAINT world_reveals_once UNIQUE NULLS NOT DISTINCT
    (target_kind, target_actor_id, target_lore_entry_id, target_objective_id,
     target_objective_task_id, target_secret_key, to_actor_id);

-- Withdrawing deletes the reveal; the log keeps who showed what to whom.
CREATE TABLE world_reveal_log (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    target_kind VARCHAR(16) NOT NULL,
    target_lore_entry_id UUID REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    target_secret_key TEXT,
    to_actor_id UUID REFERENCES world_actors(id) ON DELETE SET NULL,
    action VARCHAR(8) NOT NULL CHECK (action IN ('reveal', 'withdraw')),
    by_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX world_reveal_log_entry_idx ON world_reveal_log (target_lore_entry_id, at);

-- A link inside a secret is seen only by those who see the secret (R4).
ALTER TABLE world_lore_links ADD COLUMN secret_key TEXT;

-- A player's own notes on an entry (R7).
CREATE TABLE world_lore_player_notes (
    lore_entry_id UUID NOT NULL REFERENCES world_lore_entries(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    body TEXT NOT NULL CHECK (char_length(body) <= 20000),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (lore_entry_id, user_id)
);
