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

1. `scripts/local-ai-fetch-models.sh`, then start the suite as in
   `docs/guides/local-ai-suite.md`. `nvidia-smi` must work first.
2. Run the worker's `likeness` command on the three descriptions and one
   place in `specs/129-consistent-pictures/likeness/`. It paints the sheets,
   the views and pictures from them into a local folder, with no server.
3. The owner looks. Good enough: go on. Poor: stop and rethink.

## At the end

- SC-001: ten pictures each of three characters, shown without names; 27 of
  30 matched. SC-002: five each of two places; 8 of 10.
- SC-003: time from no sheet to a matching portrait, under five minutes.
- SC-006: update a suite with an existing key; it connects unpaired.
