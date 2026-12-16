-- Spec 105 (a world you can find your way around).
--
-- The players' recap is what the Game Master writes for players about last
-- time, apart from their own session notes, which become theirs alone
-- (FR-018). Until now any member could read the notes, so their text is
-- copied into the recap once: players keep what they could already read.
--
-- Link previews let a shared link to the world unfurl as its name, image
-- and short description (FR-035). Off by default: a world is private.
ALTER TABLE worlds
    ADD COLUMN players_recap TEXT,
    ADD COLUMN players_recap_updated_at TIMESTAMPTZ,
    ADD COLUMN link_previews BOOLEAN NOT NULL DEFAULT false;

UPDATE worlds
   SET players_recap = session_notes,
       players_recap_updated_at = now()
 WHERE session_notes IS NOT NULL AND btrim(session_notes) <> '';
