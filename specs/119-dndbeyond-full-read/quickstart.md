# Quickstart: proving spec 119

Heavy steps wait for the owner's "heavy ok"; run them one at a time under the
watchdog with `CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2` and `CARGO_TARGET_DIR`
unset.

## 1. The reader (no database)

```sh
# Regenerate the fixtures after changing characters.rs or gen.rs, then pin.
THUNDERFORGE_WRITE_FIXTURES=1 cargo test -p thunderforge-system-dnd5e-sheet --test fixtures
cargo test -p thunderforge-system-dnd5e-sheet
cargo test -p thunderforge-sheet-import
cargo test -p thunderforge-system-dnd5e --lib sheet_import
cargo check --target wasm32-unknown-unknown -p thunderforge-system-dnd5e-sheet --features wasm
```

Expected: `wizard11-cleric1` reads as contracts/reading-v2.md; spec 048's
fixtures read as before.

## 2. The pilot, locally only

```sh
cargo run -p thunderforge-system-dnd5e-sheet --example measure_corpus -- <scratchpad>/ddb-pdf/sheet.pdf
```

Expected: spec SC-001. Nothing from this run is committed.

## 3. The server

```sh
eval "$(node scripts/sqlx-dev-db.mjs)"
make sqlx-prepare
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib -- sheet_import dndbeyond mcp::reach player_leak mcp_surface"
cargo test -p thunderforge --lib mcp_mount
node scripts/check-graphql-contract.mjs --schema --fix
```

## 4. The web and the slices (one file at a time)

```sh
pnpm -F @thunderforge/web test -- import
pnpm -F @thunderforge/dnd5e test -- AbilitiesSection
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=sheet-import-full-read.spec.ts
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=dndbeyond-import-assistant.spec.ts
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 node scripts/e2e-parallel.mjs --shards=1 --only=assistants-guard.spec.ts
pnpm verify
```
