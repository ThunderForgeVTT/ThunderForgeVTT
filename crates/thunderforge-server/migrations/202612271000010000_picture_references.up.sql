-- Spec 129: a character's approved reference sheet and a location's approved
-- views, which later pictures are painted from. Design:
-- specs/129-consistent-pictures/data-model.md.

-- One per actor. The subject outlives a removed picture.
CREATE TABLE actor_reference_sheets (
    actor_id UUID PRIMARY KEY REFERENCES world_actors (id) ON DELETE CASCADE,
    subject TEXT NOT NULL CHECK (char_length(subject) BETWEEN 1 AND 120),
    current_version_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL
);

-- At most 12 per entry, checked under a lock on the entry's row. Rows
-- survive a change of the entry's kind; they are offered only while it is a
-- location.
CREATE TABLE lore_place_views (
    id UUID PRIMARY KEY,
    lore_entry_id UUID NOT NULL REFERENCES world_lore_entries (id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    words TEXT NOT NULL CHECK (char_length(words) BETWEEN 1 AND 2000),
    -- 0 is the suggested view. Deferrable, so a reorder can pass through ties.
    position INTEGER NOT NULL CHECK (position >= 0),
    current_version_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT lore_place_views_position UNIQUE (lore_entry_id, position)
        DEFERRABLE INITIALLY IMMEDIATE
);
CREATE UNIQUE INDEX lore_place_views_name ON lore_place_views (lore_entry_id, lower(name));

-- One row per approved picture. The id is the moderation entity id, of type
-- `picture_reference`. Several rows may name one stored object.
CREATE TABLE picture_reference_versions (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds (id) ON DELETE CASCADE,
    actor_id UUID REFERENCES actor_reference_sheets (actor_id) ON DELETE CASCADE,
    view_id UUID REFERENCES lore_place_views (id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK (version >= 1),
    object_key TEXT NOT NULL,
    width INTEGER NOT NULL CHECK (width > 0),
    height INTEGER NOT NULL CHECK (height > 0),
    byte_size INTEGER NOT NULL CHECK (byte_size > 0),
    -- As they were when approved; no words for an uploaded picture.
    subject TEXT,
    words TEXT,
    superseded_at TIMESTAMPTZ,
    removed_at TIMESTAMPTZ,
    object_deleted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT picture_reference_versions_owner CHECK ((actor_id IS NULL) <> (view_id IS NULL))
);
CREATE UNIQUE INDEX picture_reference_versions_actor
    ON picture_reference_versions (actor_id, version) WHERE actor_id IS NOT NULL;
CREATE UNIQUE INDEX picture_reference_versions_view
    ON picture_reference_versions (view_id, version) WHERE view_id IS NOT NULL;
CREATE INDEX picture_reference_versions_world ON picture_reference_versions (world_id);
CREATE INDEX picture_reference_versions_object ON picture_reference_versions (object_key);
CREATE INDEX picture_reference_versions_sweep ON picture_reference_versions (id)
    WHERE object_deleted_at IS NULL AND (superseded_at IS NOT NULL OR removed_at IS NOT NULL);

-- SET NULL, not NO ACTION: an owner and its versions go in one cascade, in
-- either order.
ALTER TABLE actor_reference_sheets
    ADD CONSTRAINT actor_reference_sheets_current FOREIGN KEY (current_version_id)
        REFERENCES picture_reference_versions (id) ON DELETE SET NULL;
ALTER TABLE lore_place_views
    ADD CONSTRAINT lore_place_views_current FOREIGN KEY (current_version_id)
        REFERENCES picture_reference_versions (id) ON DELETE SET NULL;

-- Stored pictures whose rows went with their character, entry or world: the
-- sweep deletes each object no version names any more (FR-033).
CREATE TABLE picture_reference_orphans (
    object_key TEXT PRIMARY KEY,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE FUNCTION picture_reference_versions_orphan()
RETURNS TRIGGER AS $$
BEGIN
    INSERT INTO picture_reference_orphans (object_key) VALUES (OLD.object_key)
    ON CONFLICT DO NOTHING;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER picture_reference_versions_orphan
AFTER DELETE ON picture_reference_versions
FOR EACH ROW WHEN (OLD.object_deleted_at IS NULL)
EXECUTE FUNCTION picture_reference_versions_orphan();

-- What a job was asked to use: at most three sheets and one view, or one
-- portrait alone. The position is the "image N" of the painted words. No
-- name is kept: a name is read from the owner, for those who may change it.
CREATE TABLE image_generation_references (
    job_id UUID NOT NULL REFERENCES image_generation_jobs (id) ON DELETE CASCADE,
    position SMALLINT NOT NULL CHECK (position BETWEEN 1 AND 4),
    kind TEXT NOT NULL CHECK (kind IN ('sheet', 'view', 'portrait')),
    version_id UUID REFERENCES picture_reference_versions (id) ON DELETE SET NULL,
    -- No foreign key: the portrait may be replaced and its row deleted.
    portrait_asset_id UUID,
    -- Kept when the version's row goes.
    version INTEGER,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL,
    PRIMARY KEY (job_id, position),
    CONSTRAINT image_generation_references_named CHECK (
        (kind = 'portrait' AND position = 1 AND portrait_asset_id IS NOT NULL
            AND version_id IS NULL AND version IS NULL)
        OR (kind <> 'portrait' AND portrait_asset_id IS NULL AND version IS NOT NULL)
    )
);
CREATE UNIQUE INDEX image_generation_references_one_view
    ON image_generation_references (job_id) WHERE kind = 'view';
CREATE INDEX image_generation_references_version
    ON image_generation_references (version_id) WHERE version_id IS NOT NULL;

-- Silence (null) counts as no.
ALTER TABLE local_ai_keys
    ADD COLUMN reported_references TEXT
        CHECK (reported_references IN ('supported', 'unsupported'));

ALTER TABLE image_generation_jobs
    -- What the generator is sent; null when the prompt goes unchanged.
    ADD COLUMN painted_prompt TEXT,
    -- The short description a sheet will carry, for `actor_sheet` jobs.
    ADD COLUMN subject TEXT CHECK (char_length(subject) BETWEEN 1 AND 120);

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_target_kind_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_target_kind_check
    CHECK (target_kind IN ('lore_entry', 'actor', 'world', 'scene', 'actor_sheet', 'place_view'));

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_role;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_role CHECK (
    (target_kind = 'actor' AND target_role IN ('portrait', 'token'))
    OR (target_kind = 'world' AND target_role IN ('icon', 'header', 'background', 'map'))
    OR (target_kind = 'lore_entry' AND (target_role IS NULL OR target_role IN ('cover', 'lead')))
    OR (target_kind = 'scene' AND (target_role IS NULL OR target_role = 'background'))
    OR (target_kind IN ('actor_sheet', 'place_view') AND target_role IS NULL)
);
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_subject
    CHECK ((target_kind = 'actor_sheet') = (subject IS NOT NULL));

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_asset_kind_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_asset_kind_check
    CHECK (asset_kind IN ('lore_image', 'actor_image', 'world_image', 'canvas_image', 'reference'));

ALTER TABLE image_generation_jobs DROP CONSTRAINT image_generation_jobs_reason_code_check;
ALTER TABLE image_generation_jobs ADD CONSTRAINT image_generation_jobs_reason_code_check
    CHECK (reason_code IN (
        'generator_unreachable', 'workflow_refused', 'out_of_memory', 'bad_output',
        'unusable_picture', 'timeout', 'worker_silent', 'not_claimed', 'cancelled', 'other',
        'declined', 'lapsed', 'sharing_stopped', 'reference_unavailable'));

ALTER TABLE image_upload_tickets
    ADD COLUMN subject TEXT CHECK (char_length(subject) BETWEEN 1 AND 120);
ALTER TABLE image_upload_tickets DROP CONSTRAINT image_upload_tickets_target_kind_check;
ALTER TABLE image_upload_tickets ADD CONSTRAINT image_upload_tickets_target_kind_check
    CHECK (target_kind IN (
        'lore', 'actor', 'world', 'scene', 'generation', 'actor_sheet', 'place_view'));
ALTER TABLE image_upload_tickets ADD CONSTRAINT image_upload_tickets_subject
    CHECK ((target_kind = 'actor_sheet') = (subject IS NOT NULL));

-- A one-fetch link to an approved picture, for an assistant to look at or
-- hand on. The secret is kept only as its hash, as image_candidate_links
-- keeps its own.
CREATE TABLE picture_reference_links (
    id UUID PRIMARY KEY,
    token_hash BYTEA NOT NULL UNIQUE,
    version_id UUID NOT NULL REFERENCES picture_reference_versions (id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    connection_id UUID REFERENCES assistant_connections (id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_by UUID REFERENCES users (id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users (id) ON DELETE SET NULL
);
CREATE INDEX picture_reference_links_version ON picture_reference_links (version_id);
