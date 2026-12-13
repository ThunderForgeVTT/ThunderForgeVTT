-- Spec 106 US4 and US6: rewards the Game Master plans and grants, applied
-- and recorded by the server, and where every inventory arrival came from.

CREATE TABLE world_objective_rewards (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    objective_id UUID NOT NULL REFERENCES world_objectives(id) ON DELETE CASCADE,
    task_id UUID REFERENCES world_objective_tasks(id) ON DELETE CASCADE,
    kind VARCHAR(16) NOT NULL
        CHECK (kind IN ('item', 'currency', 'advancement', 'boon', 'text')),
    item_id UUID REFERENCES world_items(id) ON DELETE SET NULL,
    item_name TEXT,
    amount INT CHECK (amount IS NULL OR amount >= 1),
    unit VARCHAR(32),
    title TEXT,
    body TEXT,
    known BOOLEAN NOT NULL DEFAULT false,
    position INT NOT NULL DEFAULT 0,
    created_by UUID NOT NULL REFERENCES users(id),
    updated_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- An item reward keeps its name if the item is later deleted, so only
    -- the name is required once it exists.
    CONSTRAINT world_objective_rewards_fields CHECK (
        (kind = 'item' AND item_name IS NOT NULL AND amount IS NOT NULL)
        OR (kind IN ('currency', 'advancement') AND amount IS NOT NULL AND unit IS NOT NULL)
        OR (kind = 'boon' AND title IS NOT NULL)
        OR (kind = 'text' AND body IS NOT NULL)
    )
);

CREATE INDEX world_objective_rewards_objective_idx ON world_objective_rewards(objective_id, position);

CREATE TABLE world_reward_grants (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    objective_id UUID REFERENCES world_objectives(id) ON DELETE SET NULL,
    task_id UUID REFERENCES world_objective_tasks(id) ON DELETE SET NULL,
    planned_reward_id UUID REFERENCES world_objective_rewards(id) ON DELETE SET NULL,
    objective_title TEXT,
    kind VARCHAR(16) NOT NULL
        CHECK (kind IN ('item', 'currency', 'advancement', 'boon', 'text')),
    item_id UUID REFERENCES world_items(id) ON DELETE SET NULL,
    item_name TEXT,
    amount INT,
    unit VARCHAR(32),
    unit_label TEXT,
    title TEXT,
    body TEXT,
    share VARCHAR(8) NOT NULL DEFAULT 'each' CHECK (share IN ('each', 'shared')),
    granted_by UUID NOT NULL REFERENCES users(id),
    granted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_by UUID REFERENCES users(id),
    revoked_at TIMESTAMPTZ
);

-- A planned reward stands granted at most once (FR-023).
CREATE UNIQUE INDEX world_reward_grants_planned_once
    ON world_reward_grants(planned_reward_id)
    WHERE planned_reward_id IS NOT NULL AND revoked_at IS NULL;
CREATE INDEX world_reward_grants_world_idx ON world_reward_grants(world_id, granted_at DESC);
CREATE INDEX world_reward_grants_objective_idx ON world_reward_grants(objective_id);

CREATE TABLE world_reward_receipts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    grant_id UUID NOT NULL REFERENCES world_reward_grants(id) ON DELETE CASCADE,
    actor_id UUID NOT NULL REFERENCES world_actors(id) ON DELETE CASCADE,
    actor_label TEXT NOT NULL,
    amount INT NOT NULL DEFAULT 0,
    taken_back INT NOT NULL DEFAULT 0,
    shortfall INT NOT NULL DEFAULT 0,
    position INT NOT NULL DEFAULT 0
);

CREATE INDEX world_reward_receipts_grant_idx ON world_reward_receipts(grant_id);
CREATE INDEX world_reward_receipts_actor_idx ON world_reward_receipts(actor_id);

-- Every arrival in, or reward taken back from, an inventory from now on
-- (FR-031). A row with none reads "received before tracing began".
CREATE TABLE world_inventory_movements (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    actor_id UUID NOT NULL REFERENCES world_actors(id) ON DELETE CASCADE,
    item_id UUID REFERENCES world_items(id) ON DELETE SET NULL,
    item_name TEXT NOT NULL,
    quantity INT NOT NULL,
    reason VARCHAR(16) NOT NULL
        CHECK (reason IN ('reward', 'added', 'picked_up', 'revoked')),
    grant_id UUID REFERENCES world_reward_grants(id) ON DELETE SET NULL,
    created_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX world_inventory_movements_actor_item_idx
    ON world_inventory_movements(actor_id, item_id, created_at DESC);
CREATE INDEX world_inventory_movements_item_idx ON world_inventory_movements(item_id);

ALTER TABLE world_objective_log
    ADD COLUMN grant_id UUID REFERENCES world_reward_grants(id) ON DELETE SET NULL;
