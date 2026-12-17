-- Spec 110: a one-time URL an assistant uploads one image to, for one lore
-- entry. The secret is in the URL only; the row keeps its SHA-256 hash. It
-- works once (a stored image uses it up) within ten minutes, as the person
-- who asked for it, re-checked when it is used.
CREATE TABLE lore_image_upload_tickets (
    id UUID PRIMARY KEY,
    token_hash BYTEA NOT NULL UNIQUE,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    lore_entry_id UUID NOT NULL REFERENCES world_lore_entries (id) ON DELETE CASCADE,
    -- Issued with administrator rights; honoured only while they still are.
    as_admin BOOLEAN NOT NULL DEFAULT FALSE,
    -- The assistant connection that asked, if one did: ending it ends this.
    connection_id UUID REFERENCES assistant_connections (id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL,
    -- Set while an upload is in flight and kept once it stored an image.
    used_at TIMESTAMPTZ,
    asset_id UUID REFERENCES world_lore_image_assets (id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX lore_image_upload_tickets_user ON lore_image_upload_tickets (user_id);
