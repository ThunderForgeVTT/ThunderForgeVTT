# Quickstart: Proving Rules That Act

## Prerequisites

- The checkout's own e2e stack: `make e2e-stacks` (spec 089), with
  `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1` and `TELEMETRY=false`.
- Dev engine build (`node scripts/build.mjs --only-wasm`) only if the
  condition markers or the combat wasm changed.
- For R16 only: the official SRD 5.2.1 PDF in `research/srd-5.2.1/`
  (gitignored).

## Pure rules (no stack)

```bash
cargo test -p thunderforge-rules          # manifest validation, conditions, saves, traits, status
cargo test -p thunderforge-combat         # criticals, per-part damage
cargo test -p thunderforge-pack-system-spec   # every shipped manifest still validates (genie unchanged)
cargo test -p thunderforge-content phrases    # rulesPhrases reader
cargo test -p thunderforge-system-dnd5e rules_coverage   # the coverage gate over shipped SRD content
```

Expected: the 15-condition status table in
[contracts/pack-manifest.md](contracts/pack-manifest.md) holds; the
coverage test passes against `packs/systems/dnd5e/rules-coverage.json`.

## Server (the checkout's stack)

```bash
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib combat::save"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib combat::effects"
make test-rust STACK=checkout ARGS="-p thunderforge-server --lib rules"
```

## The slice

```bash
pnpm e2e:rules
```

Scenarios it proves (spec Independent Tests):

1. **US1** Prone goblin: melee attack card shows "advantage: target is
   prone"; from 30 ft "disadvantage"; Paralyzed + hit within 5 ft →
   critical; clearing returns rolls to normal. A fighter with critical
   range 19 crits on a natural 19; after the GM switches Campaign settings
   → Critical damage to "Double the rolled total", the next critical's card
   says so and the offer is the doubled total.
2. **US2** Hold Person (Wis, DC 15) on a bandit: save rolled with Wis
   modifier, Paralyzed offered on failure, taken, end-of-turn repeat save,
   success offers the ending. With "players roll their own saves" on, the
   player's prompt rolls it.
3. **US3** Fire elemental: Fire Bolt offered as 0 "immune to fire";
   Poisoned never offered; troll takes double fire damage, offer shows
   rolled and applied.
4. **US4** Coverage page shows counts per kind; Web shows "runs partly" with
   the unexpressed part and its text; a GM mark is counted separately; a
   book import review shows statuses before keeping.

## Published numbers

```bash
node scripts/rules-coverage-metrics.mjs          # check only
node scripts/rules-coverage-metrics.mjs --write  # raise the baseline + marketing/rules-coverage.json
```

Expected: SC-002 ≥ 80% and SC-003 ≥ 95% in `marketing/rules-coverage.json`.

## Performance (SC-006)

`make test-rust STACK=checkout ARGS="-p thunderforge-server --lib combat::save::perf"`:
a `callForSave` against 8 targets completes, offers included, in < 1 s.
