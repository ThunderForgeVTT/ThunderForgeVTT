# Quickstart: proving spec 129

## Without a graphics card

1. `cargo test -p thunderforge-imagegen -p thunderforge-local-ai`: the
   capability in the hello, fetching references, never painting without them.
2. `cargo test -p thunderforge-server picture_references` and
   `image_generation` (needs the checkout's test database and bucket).
3. `cargo build -p thunderforge-local-ai && pnpm e2e:image-generation`. The
   test painter logs what it was given. Expect, in
   `image-generation-references.spec.ts`: a sheet approved and used for a
   portrait; a cover from the second view only; two characters and a view in
   one picture; refusal by a generator that cannot; a player learning
   nothing; the same through an assistant.

## On the owner's card (the stop, T018)

1. `nvidia-smi` must work first. Then fetch the model and start only the
   image server, reachable from this machine alone:

   ```sh
   scripts/local-ai-fetch-models.sh
   docker build --load -t thunderforge-sd-server apps/thunderforge-local-ai/sd-server
   docker run --rm --name tf-likeness --gpus all \
     -v "$PWD/models:/models:ro" -p 127.0.0.1:8080:8080 thunderforge-sd-server
   ```

2. In another terminal, from the repository root, paint the three characters
   and the place in `likeness/cast.json`. No ThunderForge server is involved:

   ```sh
   SQLX_OFFLINE=true cargo run -p thunderforge-local-ai -- likeness
   ```

   The sheets, the views and seven pictures land in `likeness-out/`, each
   with the words it was painted from.
3. The owner looks. Good enough: go on. Poor: stop and rethink.

### Verdict, 2026-12-29: good enough, go on

The owner voted on the twelve pictures (seed 1, RTX 3090 Ti, 79 s in all):
twelve of twelve up. "Scaling is a bit off between the races and placement on
the scene but it looks great for a start."

Known limits, seen in the same run:

- Three characters in one picture (picture 7): Maren was missing and Issarel
  was painted twice. One try, one seed; User Story 3 still has to show it.
- The relative size of the characters, and where they stand in the place.
- A flaw in a sheet carries into every picture made from it (the white mark
  on Maren's forehead).

## At the end

- SC-001: ten pictures each of three characters, shown without names; 27 of
  30 matched. SC-002: five each of two places; 8 of 10.
- SC-003: time from no sheet to a matching portrait, under five minutes.
- SC-006: update a suite with an existing key; it connects unpaired.
