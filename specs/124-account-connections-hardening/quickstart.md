# Quickstart: Proving Spec 124

All checks run against a checkout's own test stack (spec 089).

## Server tests (the proof)

```sh
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib connection_paths"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib mcp"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib image_generation"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib dndbeyond"
```

Expected: every row of `contracts/connection-paths.md` has its probes, and
each passes. Each fix in `research.md` (R1–R9) has a test that failed
before it.

## Scenarios by hand

1. **Revoke is immediate (R1)**: connect an assistant, call a tool, revoke
   it on the Connections page, call again within a second: refused.
2. **Revoked key during a wait (R2)**: start a worker with a key, revoke the
   key while it waits, ask for a picture as its owner: the worker receives
   nothing.
3. **Same answer (R4)**: as player B's assistant in a world shared with A,
   ask `imageGenerationJob` for A's job id and for a random id: identical
   text.
4. **Administrator and prompts (R3, US5)**: as an administrator, the
   Image generation panel shows counts only. As a player, report a
   generated picture from its "Generated" mark. As the administrator, open
   the record from that report: the prompt shows, and the person who asked
   for the picture has a notice saying so.
5. **D&D Beyond (R10)**: A saves a D&D Beyond sign-in; the Game Master
   imports A's private character: the import uses the Game Master's
   sign-in or fails as private; A's is never used.

## End to end

`pnpm e2e:connections` (the Connections page slice) still passes; no
user-facing change beyond the refusals above.
