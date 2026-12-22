# Quickstart: Proving Spec 125

All checks run against a checkout's own test stack (spec 089). Rust test
builds use `CARGO_INCREMENTAL=0` under the memory watchdog.

## Server tests (the proof)

```sh
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib sharing"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib image_generation"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib connection_refusals"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib mcp::reach"
```

Expected: every row of [contracts/sharing-paths.md](contracts/sharing-paths.md)
passes, and every spec 124 test in `image_generation` and `mcp` passes
unchanged (research D2). The pure rules run without a database:

```sh
cargo test -p thunderforge-server --lib sharing::rules sharing::queue
```

## Web unit tests

```sh
pnpm -F @thunderforge/web test -- connections generator sharing
```

## End to end (the slice)

```sh
cargo build -p thunderforge-local-ai   # debug worker: paints test pictures
pnpm e2e:shared-connections
```

Expected: green. The slice's own specs are `apps/web/e2e/shared-connections-*.spec.ts`;
its neighbours (see `scripts/e2e/slices.json`) cross the Connections page,
the world Connections page and the Generate dialog.

## Scenarios by hand (dev stack, `pnpm dev`)

1. **Share (US1)**: as A, pair a debug worker; on Connections → Local AI
   suites, "Share with a world" → W, run at once. As B (no generator), open
   B's character → Portrait → Generate: the choice shows "A's generator —
   Online" and the line naming A's computer. Generate, accept. A's share
   row lists the request (no prompt, no picture). The picture's "Generated"
   record names B and "shared by A".
2. **Approval (US2)**: switch W's share to "Wait for my approval". B asks;
   B sees "Waiting for A to approve"; A has a notice and the request in
   "Waiting for you" with B's description. Decline with a reason: B sees it.
3. **Limits (US3)**: cap 1, own characters only. B's second request today
   is refused with when it resets; B asking for a lore cover is refused
   naming what may be asked for. A's own job while B's is queued runs
   first.
4. **Pause and stop (US4)**: pause → B refused "paused"; resume → works;
   stop with B's job queued → it ends "sharing stopped".
5. **Game Master (US5)**: as W's GM, open the world's Connections page,
   turn sharing off: A's share ends and A has a notice; A's "Share with a
   world" lists W disabled.
6. **Assistant parity**: through an assistant with `images:share`,
   `myConnectionShares`, `pendingSharedRequests`, `approveSharedRequest`;
   through B's assistant, `worldConnectionShares` then `generateImage` with
   `shareId`.
