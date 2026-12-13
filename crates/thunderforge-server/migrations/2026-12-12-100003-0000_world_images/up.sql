-- Spec 105: a world's look (FR-030). Each image is optional, one per role,
-- stored as WebP at worlds/{id}.webp with a thumbnail beside it.
CREATE TABLE world_images (
    id UUID PRIMARY KEY,
    world_id UUID NOT NULL REFERENCES worlds(id) ON DELETE CASCADE,
    role VARCHAR(16) NOT NULL CHECK (role IN ('icon', 'header', 'background', 'map')),
    uploaded_by UUID NOT NULL REFERENCES users(id),
    content_type TEXT NOT NULL,
    byte_size BIGINT NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT world_images_one_per_role UNIQUE (world_id, role)
);
