# Quickstart: proving spec 128

Run heavy steps one at a time under the shared lock and watchdog, with
`CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=4` and `CARGO_TARGET_DIR` unset.

1. Wrapper: `cargo test -p thunderforge-dice` — limits, parity against
   `fixtures/old-engine.json`, stored shapes, dialect guard, façade.
2. Lint: `make lint` (host and wasm). Add `mbr_dice::DiceFormula::parse("1d6")`
   anywhere outside the wrapper: lint fails naming the replacement.
3. Canvas: `cargo test -p thunderforge-canvas-core dice_throw`.
4. Combat and pack: `cargo test -p thunderforge-combat`,
   `cargo test -p thunderforge-system-dnd5e` (pack server crate).
5. Server: `make test-rust STACK=checkout ARGS="roll"`, `ARGS="combat"`,
   `ARGS="save"`, `ARGS="reroll"`, `ARGS="discord::post"`,
   `ARGS="mutations_roll_limits"`.
6. Web: `pnpm -F @thunderforge/web test -- RollEntry`; dice-throw tests.
7. Engine: `node scripts/build.mjs --only-wasm` (dev).
8. e2e, one worker, `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1`:
   `dice-roll.spec.ts`, `pnpm e2e:combat`, `pnpm e2e:rules`,
   `genie-manifestation-roll.spec.ts`.
9. `make ci`.

Expected: all green; refusal wording unchanged; no `mbr-dice` dependency
outside `crates/thunderforge-dice`.
