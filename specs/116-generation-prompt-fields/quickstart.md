# Quickstart: proving spec 116

Prerequisites: the checkout's stack (`make e2e-stacks`), the RustFS bucket,
and a debug worker (`cargo build -p thunderforge-local-ai`).

1. Library and worker: `cargo test -p thunderforge-imagegen` (shipped
   workflows state FLUX ignored, Qwen honoured; the statement is stripped;
   the hello carries it) and `cargo test -p thunderforge-local-ai`.
2. Server: `cargo test -p thunderforge-server image_generation` (hello
   stores it; old hello is unknown; claim drops the text for an ignoring
   key and routes to a free honouring key; status combines keys and returns
   the tips; job and record say used / not used).
3. Web: `pnpm --filter web exec vitest run src/components/images` (the
   negation hint, the field mode for each capability).
4. Slice: `pnpm e2e:image-generation`, or only
   `image-generation-leave-out.spec.ts` while iterating: a worker started
   with `IMAGEGEN_NEGATIVE_PROMPT=ignored` gives a dialog with tips and no
   field, and an API request with leave-out text whose job says "not
   used"; one with `honoured` gives the field.
5. By hand: run the suite with the FLUX workflow; the profile reads
   "Leave out: not used"; switch to Qwen-Image; it reads "used" and the
   field returns.
