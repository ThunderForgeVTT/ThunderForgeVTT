-- Spec 126 R6, R7, R7b, R9: saves resolved on the server, the effects a
-- source keeps running, critical hits, and the outcomes offered.

-- ---------------------------------------------------------------------------
-- World setup switches (GM only, app only; Constitution VIII 1.10.0).
-- ---------------------------------------------------------------------------
-- R7: off by default; the server rolls, as it does for attacks.
ALTER TABLE worlds
    ADD COLUMN players_roll_saves BOOLEAN NOT NULL DEFAULT false;
-- R7b (owner decision O1): null is the system's `combat.critical.damage`.
ALTER TABLE worlds
    ADD COLUMN critical_damage TEXT NULL
        CHECK (critical_damage IN ('roll_dice_twice', 'double_total'));

-- ---------------------------------------------------------------------------
-- Active effects (R9): one row per effect a source keeps running on the board.
-- ---------------------------------------------------------------------------
CREATE TABLE world_active_effects (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    scene_id UUID NOT NULL REFERENCES scenes(scene_id) ON DELETE CASCADE,
    -- Null for a trap, or once the caster's token is deleted.
    caster_token_id UUID NULL REFERENCES tokens(token_id) ON DELETE SET NULL,
    -- Concentration is the actor's.
    caster_actor_id UUID NULL,
    ability_id UUID NULL REFERENCES world_abilities(id) ON DELETE SET NULL,
    item_id UUID NULL REFERENCES world_items(id) ON DELETE SET NULL,
    -- The name as it was when the effect started, for the play log.
    name TEXT NOT NULL,
    concentration BOOLEAN NOT NULL DEFAULT false,
    -- The turn order it was started in.
    combat_id UUID NULL REFERENCES world_combats(id) ON DELETE SET NULL,
    ends_round INTEGER NULL,
    ends_combatant_id UUID NULL,
    ends_at TEXT NULL CHECK (ends_at IN ('start', 'end')),
    -- Minutes outside a turn order: shown, ended by people.
    ends_wall_clock TIMESTAMP NULL,
    -- `{ ability, dc, at }`.
    repeat JSONB NULL,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'ended')),
    ended_reason TEXT NULL CHECK (ended_reason IN (
        'duration', 'concentration_lost', 'concentration_replaced',
        'incapacitated', 'by_person', 'saved')),
    created_by UUID NOT NULL REFERENCES users(id),
    updated_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT world_active_effects_ended_has_reason
        CHECK ((status = 'ended') = (ended_reason IS NOT NULL))
);

CREATE INDEX world_active_effects_concentration_idx ON world_active_effects (caster_actor_id)
    WHERE status = 'active' AND concentration;
CREATE INDEX world_active_effects_combat_idx ON world_active_effects (combat_id)
    WHERE status = 'active';

-- ---------------------------------------------------------------------------
-- Saves (R6): one row per target of one call.
-- ---------------------------------------------------------------------------
CREATE TABLE world_saves (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    scene_id UUID NOT NULL REFERENCES scenes(scene_id) ON DELETE CASCADE,
    -- Groups the saves of one `callForSave` (US2-4).
    action_id UUID NOT NULL,
    effect_id UUID NULL REFERENCES world_active_effects(id) ON DELETE CASCADE,
    cause TEXT NOT NULL CHECK (cause IN ('ability', 'item', 'ad_hoc', 'repeat', 'concentration')),
    target_token_id UUID NOT NULL REFERENCES tokens(token_id) ON DELETE CASCADE,
    ability TEXT NOT NULL,
    dc INTEGER NOT NULL,
    -- Null while awaiting a roll.
    roll_id UUID NULL REFERENCES world_roll_records(id) ON DELETE SET NULL,
    total INTEGER NULL,
    status TEXT NOT NULL CHECK (status IN (
        'rolled', 'awaiting_roll', 'needs_modifier', 'auto_failed', 'not_rolled')),
    outcome TEXT NULL CHECK (outcome IN ('success', 'failure')),
    -- Fixed codes: `condition:<id>:<effect>`, `immune_condition:<id>`.
    reasons TEXT[] NOT NULL DEFAULT '{}',
    -- FR-014: the cause's.
    visibility TEXT NOT NULL CHECK (visibility IN ('everyone', 'gm_eyes', 'gm_only')),
    created_by UUID NOT NULL REFERENCES users(id),
    updated_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX world_saves_scene_idx ON world_saves (scene_id, created_at DESC, id DESC);
CREATE INDEX world_saves_action_idx ON world_saves (action_id);
CREATE INDEX world_saves_effect_idx ON world_saves (effect_id) WHERE effect_id IS NOT NULL;

-- ---------------------------------------------------------------------------
-- Critical hits (R2): an attack's outcome may be critical.
-- ---------------------------------------------------------------------------
ALTER TABLE world_attacks DROP CONSTRAINT world_attacks_outcome_check;
ALTER TABLE world_attacks ADD CONSTRAINT world_attacks_outcome_check
    CHECK (outcome IN ('hit', 'critical', 'miss', 'no_defence', 'no_target'));

-- ---------------------------------------------------------------------------
-- Offers (R6, R10): conditions, their endings and effect endings are offered
-- like damage; damage records what was rolled and what each part became.
-- ---------------------------------------------------------------------------
ALTER TABLE world_offers DROP CONSTRAINT world_offers_kind_check;
ALTER TABLE world_offers ADD CONSTRAINT world_offers_kind_check
    CHECK (kind IN ('damage', 'healing', 'condition', 'condition_end', 'effect_end'));
ALTER TABLE world_offers
    ADD COLUMN rolled_amount INTEGER NULL,
    -- `[{ type, rolled, applied, reasons }]`.
    ADD COLUMN parts JSONB NULL,
    ADD COLUMN save_id UUID NULL REFERENCES world_saves(id) ON DELETE CASCADE,
    ADD COLUMN effect_id UUID NULL REFERENCES world_active_effects(id) ON DELETE CASCADE,
    ADD COLUMN condition_id TEXT NULL,
    ADD COLUMN level SMALLINT NULL CHECK (level IS NULL OR level BETWEEN 1 AND 20),
    ADD CONSTRAINT world_offers_condition_named
        CHECK (kind NOT IN ('condition', 'condition_end') OR condition_id IS NOT NULL);

CREATE INDEX world_offers_save_idx ON world_offers (save_id) WHERE save_id IS NOT NULL;
CREATE INDEX world_offers_effect_idx ON world_offers (effect_id) WHERE effect_id IS NOT NULL;
