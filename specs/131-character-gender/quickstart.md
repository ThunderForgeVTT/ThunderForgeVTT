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

- 2026-12-30, pictures painted through the app on the merged wording (random
  seeds, each painted once), judged by the owner on a page without answers:
  - **SC-001: 23 of 30. Not met (28 needed); accepted by the owner.** Both
    women 10 of 10, the man 3 of 10. All seven misses were "can't tell" on
    "a slender innkeeper with a long blond braid and a green apron"; no
    picture was judged the opposite of its answer. The generator was told
    "man" every time, but his sheet already looked androgynous and the later
    pictures copied it. The guide now says to redraw such a sheet before
    approving it. Stronger wording ("a masculine face") was not tried: it
    would push every character towards a stereotype.
  - SC-002: 10 of 10. Met.
  - SC-004: 30 of 30. Met (characters only; places are not touched).
  - Also seen: the innkeeper was painted twice in 2 of his 10 pictures, as
    in spec 129's own test. Not covered by this spec.
  - SC-003: 63 s from asking for the sheet to accepting the portrait. Met.
    The owner by hand on a warmed-up suite (server times; typing the first
    description is not in them). Described once; sheet, token and portrait
    were each accepted at the first try, and the owner said it "worked
    great". The character already had an old, unanswered sheet, which the new
    one replaced; the steps are the same as from no sheet.
