# Quickstart: spec 122

All heavy commands run under the shared lock and watchdog (see the brief):
`flock <scratchpad>/heavy.lock env FLOOR_MB=4000 <scratchpad>/watchdog.sh <cmd>`,
with `CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=4`.

1. Reader: `cargo test -p thunderforge-system-dnd5e-sheet` — the party
   fixtures read the elided save modifier, kind-first defences, choices and
   qualified species traits; `cargo check --target wasm32-unknown-unknown -p
   thunderforge-system-dnd5e-sheet --features wasm`.
2. Planner: `cargo test -p thunderforge-sheet-import` — identity hashing,
   choice joins.
3. Refine: `cargo test -p thunderforge-system-dnd5e --lib` — link attack,
   identity, details, Rage.
4. Server: `make test-rust STACK=checkout ARGS="-p thunderforge-server --lib --
   sheet_import combat::weapon staged_content actor_abilities"` — two
   characters in one world each roll their own Unarmed Strike; a re-import
   corrects a link that held another character's numbers.
5. Web: `pnpm -F web exec vitest run characterRolls rows`.
6. Browser reader: `wasm-pack build` into `dist/sheet-dnd5e`, then e2e one
   file at a time: `sheet-import-full-read`, `sheet-import-reimport`, …
7. Locally only, never committed: re-read the four owner sheets with
   `measure_corpus` and check SC-001 to SC-004 by counts.
