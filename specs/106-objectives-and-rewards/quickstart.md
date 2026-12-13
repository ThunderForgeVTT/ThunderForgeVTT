# Quickstart: proving spec 106

Run from the repository root. On the shared box, run every cargo and e2e
command under the memory watchdog with one build job, logs to files.

## Iterating

```bash
# server: visibility, settling, granting, splitting, revoking, log, links
make test-rust STACK=checkout ARGS='-p thunderforge-server --lib -j 1 -- objectives'
make test-rust STACK=checkout ARGS='-p thunderforge-server --lib -j 1 -- rewards'
# manifest block
cargo test -p thunderforge-pack-system-spec -j 1 rewards
# the GraphQL contract after any schema change
CARGO_BUILD_JOBS=1 node scripts/check-graphql-contract.mjs --schema --fix
CARGO_BUILD_JOBS=1 node scripts/check-graphql-contract.mjs
# web
(cd apps/web && pnpm exec tsc --noEmit -p tsconfig.json)
(cd apps/web && pnpm exec vitest run src/pages/world/objectives)
# one e2e spec at a time
THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1 CARGO_BUILD_JOBS=1 \
  node scripts/e2e-parallel.mjs --shards=1 --only=e2e/objectives-write.spec.ts
```

## The slice

```bash
pnpm e2e:objectives
```

## Scenarios

1. **Write (US1).** As the GM, open `/world/:id/objectives`, write
   "Clear the chapel of ghouls" with a giver, a place and
   `[[Mayor Aldren]]` in its text, three sub-tasks (one optional, one
   hidden), two tags. The address is `/world/:id/objectives/<uuid>`.
   Filter by status and tag; search a word of the text. A player's
   `worldObjectives` is empty and the address answers "not found".
2. **Show (US2).** Show the objective to the party: both players see it in
   the play dock's Objectives panel and on their homes within 2 s, without
   the hidden sub-task. Show a secret sub-task to one character: only that
   player sees it, marked as theirs alone. Withdraw: it is gone.
3. **Progress (US3).** In play, clear a sub-task, complete the objective,
   reopen it. A player's attempt is refused. Clear a hidden sub-task with
   the default: players now see it. Fail another hidden one: they do not.
4. **Rewards (US4).** Plan "200 gp", the ring, and a boon on a sub-task.
   Complete, grant the gold shared among four (the split shown first),
   the ring to the wizard. The wizard's sheet shows +50 gp and the ring in
   the inventory. Granting the gold again is refused, naming whom. Revoke
   the ring after it was given away: the shortfall is named. On a Roll
   for Shoes world, currency is not offered and 1 XP each lands on the
   sheets.
5. **Log (US5).** The world's log lists each step newest first; a
   player's omits the hidden failure and anything "written"; the wizard's
   log lists the ring and the gold.
6. **Trace (US6).** From the wizard's inventory, "Where from?" on the
   ring reads the objective, the GM and when. An item added before this
   feature reads "Received before tracing began". The ring's item page
   lists who received it.
7. **Links (US7).** The mayor's page and the chapel's lore page list the
   objective; a lore entry's `[[Clear the chapel of ghouls]]` is a link
   for those who see the objective and words for others.
