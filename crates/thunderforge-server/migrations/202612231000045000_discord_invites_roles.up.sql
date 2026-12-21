-- Spec 123 US4 and US5: invites sent through Discord, and the roles that
-- limit who may be invited (research D13).

-- Who joined through an invite, and when; and what became of a member who
-- later lost the Discord role they joined through (FR-038): `told` (the
-- Game Master sees it with one action to remove them), `removed`, or
-- `dismissed` (the Game Master kept them).
ALTER TABLE discord_invites
    ADD COLUMN used_by        uuid REFERENCES users (id) ON DELETE SET NULL,
    ADD COLUMN used_at        timestamptz,
    ADD COLUMN role_lost_at   timestamptz,
    ADD COLUMN role_loss      text CHECK (role_loss IN ('told', 'removed', 'dismissed')),
    ADD CONSTRAINT discord_invites_used CHECK ((state = 'used') = (used_at IS NOT NULL));
CREATE INDEX discord_invites_used_by_member ON discord_invites (discord_user_id)
    WHERE state = 'used';

-- A direct message to one member (an invite), rather than a post to the
-- world's channel. The companion reads it as it reads every post.
ALTER TABLE discord_posts ADD COLUMN recipient_discord_user_id text;
ALTER TABLE discord_posts DROP CONSTRAINT discord_posts_kind_check;
ALTER TABLE discord_posts ADD CONSTRAINT discord_posts_kind_check CHECK (kind IN (
    'roll', 'session_started', 'session_ended', 'recap', 'joined', 'notice', 'invite'));
ALTER TABLE discord_posts ADD CONSTRAINT discord_posts_invite_recipient
    CHECK ((kind = 'invite') = (recipient_discord_user_id IS NOT NULL));
