# Quickstart: proving spec 131

## Without a graphics card

1. `cargo test -p thunderforge-server --lib picture_references`,
   `image_generation` and `image_upload_tickets` (checkout test database
   and bucket): the wording, the refusal, saving on approval, copying,
   exporting, and a player learning nothing.
2. `pnpm -F @thunderforge/web test` for the dialog, panel and field.
3. `pnpm e2e:image-generation`, or while iterating only
   `image-generation-references.spec.ts`. The test painter logs the words it
   was given. Expect: a sheet drawn with an empty Clothes and pose; a later
   token whose words say woman; an old sheet answered without a new version;
   an upload that waits for the answer.

## With the owner, on their card

1. SC-001: three characters described without a gendered word, ten later
   pictures each, only a scene in the words. At least 28 of 30.
2. SC-002: ten sheets with Clothes and pose empty. At least nine show the
   character alone.
3. SC-004: spec 129's matching test again. At least 27 of 30.
4. SC-003: from no sheet to a matching portrait in under five minutes,
   describing the character once.

Results are recorded here.
