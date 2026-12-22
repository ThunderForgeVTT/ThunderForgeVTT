-- Spec 126 T063 (FR-035): an anchored entry (a spell, a creature) keeps the
-- text it carries beyond its labelled fields, so its rules can be read and
-- its status shown when a Game Master reviews a book. Spec 049 FR-001b's
-- structural guard said the opposite: a row with text could hold no fields.
-- Prose entries still never carry fields — the prose reader has nowhere to
-- put any — but a row can no longer tell its shape apart from its columns,
-- so the guard goes. The text stays in the importer's own library, as every
-- uploaded entry does (spec 049 SC-008: never shared).

ALTER TABLE compendium_entries DROP CONSTRAINT compendium_entries_prose_has_no_fields;
