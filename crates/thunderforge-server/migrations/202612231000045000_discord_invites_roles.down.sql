DELETE FROM discord_posts WHERE kind = 'invite';
ALTER TABLE discord_posts DROP CONSTRAINT discord_posts_invite_recipient;
ALTER TABLE discord_posts DROP CONSTRAINT discord_posts_kind_check;
ALTER TABLE discord_posts ADD CONSTRAINT discord_posts_kind_check CHECK (kind IN (
    'roll', 'session_started', 'session_ended', 'recap', 'joined', 'notice'));
ALTER TABLE discord_posts DROP COLUMN recipient_discord_user_id;

DROP INDEX discord_invites_used_by_member;
ALTER TABLE discord_invites
    DROP CONSTRAINT discord_invites_used,
    DROP COLUMN role_loss,
    DROP COLUMN role_lost_at,
    DROP COLUMN used_at,
    DROP COLUMN used_by;
