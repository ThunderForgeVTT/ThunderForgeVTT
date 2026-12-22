# Tasks: Rules That Act — Conditions, Saving Throws, Resistances, and Knowing What Runs

**Input**: `specs/126-rules-that-act/` (spec.md, plan.md, research.md
R1–R20 and O1–O4, data-model.md, contracts/pack-manifest.md,
contracts/graphql.md, contracts/coverage-json.md, quickstart.md)

**Tests**: required, tests first. The owner requires every failing test to
be **seen failing before the implementation it proves**: for each task
marked "test first", write the test, **run it red, keep the log** in
`specs/126-rules-that-act/red/<task id>.log` (the command at the top, the
failing output below, trimmed to the failures), and commit the test and its
log together before the implementation task starts. A test that passes on
first run proves nothing new: say so in the commit and tighten it until it
fails for the right reason.

**Proving a task**: `cargo test -p <crate> <module>` for pure crates;
`make test-rust STACK=checkout ARGS="-p thunderforge-server --lib <module>"`
for the server (`CARGO_INCREMENTAL=0` for heavy builds); `pnpm e2e:rules`
for the slice, single spec files while iterating. Never the full suite.

**Owner decisions** (research O1–O4, all decided 2026-12-21; spec
Clarifications) are built where they bite: T019/T023/T024/T027/T029/T035 (O1
critical range, widenings and the world's critical damage mode), T040/T048
(O2 durations end on their own, announced), T066–T069 (O3 the whole SRD
5.2.1, generated), T093 (O4 constitution 1.10.0).

## Phase 1: Setup

- [X] T001 Re-check that the migration timestamps of research R19 are still later than every migration on main and on every local branch (`git ls-tree -r <branch> crates/thunderforge-server/migrations`), and that event codes 50–52 are free (`world_events.rs` on every branch); if taken, pick the next free values and update research R18/R19, data-model.md and contracts/graphql.md in the same commit.
- [X] T002 Create the crate `crates/thunderforge-rules` (lib, `crate-type = ["cdylib","rlib"]`, a `wasm` feature like `thunderforge-combat`; deps: serde, serde_json, schemars, `thunderforge-canvas-core` only; no sqlx, no network); add it to the root `Cargo.toml` workspace members, the wasm build list in `scripts/shared.mjs` and the wasm clippy list in `Makefile` (`lint-wasm`); empty modules `manifest`, `block`, `conditions`, `saves`, `traits`, `status` registered in `src/lib.rs`.
- [ ] T003 [P] Add the `rules` slice to `scripts/e2e/slices.json` (own `rules-`; neighbours `combat-attack.spec.ts`, `combat-hit-points.spec.ts`, `combat-turn-order.spec.ts`, `system-conditions.spec.ts`, `book-import-review.spec.ts`, `genie-conditions.spec.ts`, each with its seam from plan.md; `paths` from plan.md) and `e2e:rules`, `e2e:rules:integration` to the root `package.json`; `pnpm verify`'s e2e-slices check must pass.
- [X] T004 [P] Write the ADR `docs/adrs/<yyyymmdd>-<next n>-rules_as_declared_effects.md`: condition effects, saves and damage traits as declared data run by `thunderforge-rules`; status derived, never stored; "runs" earned only by data (research R1, R3, R12); links ADR-029, ADR-051, ADR-060, ADR-062, ADR-074, ADR-096.

## Phase 2: Foundational (blocks every story)

### Tests first

- [X] T005 [P] Test first: `crates/thunderforge-rules/src/manifest_tests.rs`: one failing manifest per validation rule V1–V9 of contracts/pack-manifest.md, each asserting the error names the offending id/path; a manifest with none of the new fields validates. Run it red, keep the log.
- [X] T006 [P] Test first: `crates/thunderforge-pack-system-spec/src/bundled_manifests_tests.rs`: add a case that genie's `system.json` parses with its three conditions carrying no `effects` and produces exactly today's `SystemCondition` values (FR-042), and a case that a `SystemCondition` with an unknown key under `effects` is refused (`deny_unknown_fields`, ADR-029). Run it red (the second fails until T008), keep the log.

### Implementation

- [X] T007 Write the shapes in `crates/thunderforge-rules/src/manifest.rs` per data-model.md: `ConditionEffects`, `RollEffect`, `Restriction`, `SpeedEffect`, `ConditionDamage`, `RulingItem`, `ConditionLevels`, `CombatCritical`, `AdvantageRule`, `CombatSaves`, `DamageTraitsRule`, `RulesPhrase`; every struct `deny_unknown_fields`, every field optional with `#[serde(default)]`, schemars derives; and `validate_rules_content(manifest: &serde_json::Value) -> Vec<String>` implementing V1–V9.
- [X] T008 In `crates/thunderforge-pack-system-spec/src/conditions.rs` add `effects: Option<ConditionEffects>` and `levels: Option<ConditionLevels>` to `SystemCondition`; in `crates/thunderforge-combat/src/manifest.rs` add `critical`, `advantage`, `saves`, `damage_traits` to `SystemCombat` (types from `thunderforge-rules`; combat gains that dependency); add `rules_phrases` to `SystemManifest` in `crates/thunderforge-pack-system-spec/src/lib.rs`; call `validate_rules_content` from `validate_system_manifest`. T005 and T006 go green.
- [X] T009 Write `RulesBlock` and its parts in `crates/thunderforge-rules/src/block.rs` per data-model.md (`SaveDecl`, `DcRule`, `Outcome`, `Repeat`, `Duration`, `Part`, `PartRef`, `MissingKind`, `CriticalWidening`), `deny_unknown_fields`, with `RulesBlock::validate(&self, manifest) -> Result<(), Vec<String>>` (ability keys, condition ids, damage types exist; `critical.from` within the attack die's faces). Unit tests in `block_tests.rs` (test first, run red, keep the log).
- [X] T010 Migration `crates/thunderforge-server/migrations/202612261000000000_condition_sources.{up,down}.sql` per data-model.md (`source_key` default `'manual'`, `level`, PK change; down restores the old PK keeping one row per `(actor_id, condition_id)`).
- [X] T011 Migration `crates/thunderforge-server/migrations/202612261000010000_entry_rules.{up,down}.sql`: `rules` JSONB on `world_abilities`, `world_items`, `compendium_entries`; `damage_type` TEXT on `world_ability_effects`, `world_item_effects`.
- [X] T012 Migration `crates/thunderforge-server/migrations/202612261000020000_saves_and_effects.{up,down}.sql`: `world_active_effects`, `world_saves` (with indexes from data-model.md), `worlds.players_roll_saves`, `worlds.critical_damage` (nullable, CHECK `roll_dice_twice`/`double_total`; R7b), `world_attacks` outcome check gains `critical`, `world_offers` kind check gains `condition`, `condition_end`, `effect_end` and new columns `rolled_amount`, `parts`, `save_id`, `effect_id`, `condition_id`, `level` with a check that `condition_id` is set for the two condition kinds.
- [X] T013 Migration `crates/thunderforge-server/migrations/202612261000030000_rules_marks.{up,down}.sql`: `world_rules_marks` per data-model.md.
- [X] T014 Run the migrations against the checkout stack and regenerate `.sqlx/` (`make sqlx-prepare`); `make test-rust STACK=checkout ARGS="-p thunderforge-server --lib actor_conditions combat::offers"` stays green on the changed PK and checks.
- [X] T015 [P] Event codes in `crates/thunderforge-server/src/world_events.rs`: `EVENT_CODE_SAVE_MADE` (50), `EVENT_CODE_EFFECT_CHANGED` (51), `EVENT_CODE_RULES_MARK_CHANGED` (52) with payload builders (ids only); labels `save_made`, `effect_changed`, `rules_mark_changed` in `telemetry/event_names.rs` and its count 40 → 43; TS constants beside `ATTACK_MADE_EVENT_CODE` in `apps/web/src/engine/world/sync/playPanels.ts`.
- [X] T016 [P] Telemetry: add `thunderforge.saves`, `thunderforge.offers`, `thunderforge.rules_coverage` to `INSTRUMENTS` in `crates/thunderforge-telemetry-policy/src/lists.rs` with the fixed values of research R20; build them in `crates/thunderforge-server/src/telemetry/instruments.rs`; a `rules/metrics.rs` with `bounded(value, LIST)` helpers like `image_generation/metrics.rs`. The policy crate's tests pass.

**Checkpoint**: manifests carry effects; the schema holds sources, saves, effects and marks; nothing acts yet.

## Phase 3: User Story 1 — A condition changes what happens (P1) 🎯 MVP

**Goal**: the 15 5e conditions act on attacks, saves and checks, flag actions and movement, imply others and carry levels; every changed roll names the condition.

**Independent test**: Prone goblin → melee advantage "target is prone", 30 ft disadvantage; Paralyzed → melee hit within 5 ft is critical; clear → normal.

### Tests first

- [X] T017 [P] [US1] Test first: `crates/thunderforge-rules/src/conditions_tests.rs`: effective set (two sources, removal of one keeps it; implied Incapacitated and Prone from Unconscious; removing Paralyzed keeps a separately applied Incapacitated — FR-004); `modify()` for each `apply` kind with `withinFeet`/`beyondFeet` and unknown distance; advantage `cancel` combination with the attacker's choice; Exhaustion level 3 → penalty 6 on every d20 test; reasons name condition and effect. Run it red, keep the log.
- [X] T018 [P] [US1] Test first: `crates/thunderforge-system-dnd5e` test `packs/systems/dnd5e/server/src/dnd5e_conditions_tests.rs`: the 5e manifest's 15 conditions produce exactly the effects and statuses of the table in contracts/pack-manifest.md (SC-001's data half). Run it red, keep the log.
- [X] T019 [P] [US1] Test first: `crates/thunderforge-combat/src/attack_tests.rs` (or a new `critical_tests.rs`): `crit_on_hit` makes a hit `critical`; `roll_dice_twice` doubles dice not modifiers (`2d6+3` → `4d6+3`); `double_total` rolls once and doubles the whole total (`2d6+3` scripted to 10 → 20); a system without `critical` never crits; a natural 20 crits only when declared; a widening `from: 19` (actor or ability) makes 19 and 20 crit and a natural 18 not, and a widening never narrows (`from: 20` with a 19–20 actor range stays 19–20); each critical names its reason (`critical:natural:<face>`, `critical:range:<from>:<source>`) (O1). Use `ScriptedDice`. Run it red, keep the log.
- [X] T020 [P] [US1] Test first: `crates/thunderforge-server/src/combat/attack_conditions_tests.rs` (register in `combat/mod.rs`): `make_attack_pg` against a Prone target within 5 ft records advantage and facet `condition:prone:advantage`; at 30 ft disadvantage; Paralyzed + hit within 5 ft → outcome `critical`; attacker Poisoned → disadvantage; an Incapacitated attacker's attack is recorded with flag `condition_forbids_action` and not refused (FR-003); no positions + `declaredWithinFeet` true → flag `distance_declared`; no answer → `distance_unknown`, effect not applied (R11). Run it red, keep the log.
- [X] T021 [P] [US1] Test first: `crates/thunderforge-server/src/actor_conditions_tests.rs`: apply with `level` raises Exhaustion up to `levels.max`; `clearActorCondition` removes only the `manual` source; `held` answers sources, level and derived `implied`; `rollCheck` for an Exhausted actor applies the penalty and names it. Run it red, keep the log.
- [ ] T022 [P] [US1] Test first: `apps/web/e2e/rules-conditions.spec.ts`: one test per 5e condition, all fifteen (SC-001: "each proven by a test at the table"), each asserting at the table what contracts/pack-manifest.md's row declares: the Independent Test for Prone and Paralyzed (30 ft, crit within 5 ft, clear → normal); Blinded, Invisible, Poisoned, Restrained, Frightened attack cards; Stunned, Petrified, Unconscious auto-failed Strength save and implied conditions; Incapacitated and Unconscious actions flagged not refused; Grappled and Restrained movement speed 0 flagged; Exhaustion level on token badge and sheet with the d20 penalty; Petrified resistance on a damage offer (after US3, else marked `test.fixme` with the task id); Charmed and Deafened reminder texts (US1-6). Run it red (`pnpm e2e:rules` with `--only=rules-conditions`), keep the log.
- [X] T023 [P] [US1] Test first: `crates/thunderforge-server/src/combat/critical_tests.rs` (register in `combat/mod.rs`), scripted dice: in a world on the default, a natural 20 hit is `critical` with facets `critical:natural:20` and `critical_damage:roll_dice_twice` (dice twice, modifiers once); a natural 19 by an actor whose `trait_data.critical_range` is 19 is `critical` with `critical:range:19:actor`, and the same roll by an actor without it is an ordinary hit; an ability with `rules.critical.from: 19` crits on 19 for its own attacks only; a Paralyzed target hit within 5 ft is critical and uses the world's mode; after `updateWorldCriticalDamage(DOUBLE_TOTAL)` by a GM, a critical `2d6+3` scripted to 10 offers 20 with `critical_damage:double_total`, and `null` restores the default (`World.criticalDamage.isDefault`); a player calling it is refused; a world whose system declares no criticals answers `NO_CRITICALS`; `mcp_surface_tests` find `updateWorldCriticalDamage` in `NOT_EXPOSED` with reason R7 and `World.criticalDamage` readable through `world:read`. Run it red, keep the log.
- [ ] T024 [P] [US1] Test first: `apps/web/e2e/rules-criticals.spec.ts`: a fighter whose sheet sets critical range 19 (source "Improved Critical") attacks with a scripted natural 19 and the card reads "critical: natural 19 (range 19–20, from Improved Critical)" with dice rolled twice; the GM switches Campaign settings → Critical damage to "Double the rolled total" and the next critical's card says "critical damage: doubled total" with the doubled amount offered; a genie world's settings show no critical damage control. Run it red (`pnpm e2e:rules --only=rules-criticals`), keep the log.

### Implementation

- [X] T025 [US1] `crates/thunderforge-rules/src/conditions.rs`: `effective(rows, manifest) -> EffectiveConditions` (sources, derived implications with cycle guard, levels) and `modify(input) -> RollModification { advantage, auto_fail, crit_on_hit, penalty, reasons }`, plus `restrictions()` and `speed()`; T017 green.
- [X] T026 [US1] Declare the 15 conditions' `effects`, `ruling` and Exhaustion `levels` in `packs/systems/dnd5e/system.json` per contracts/pack-manifest.md, from SRD 5.2.1's conditions text (quote each rule from the official document, never memory); T018 green.
- [X] T027 [US1] Critical hits in `crates/thunderforge-combat/src/attack.rs`: `judge` returns `critical` when `crit_on_hit`, a declared natural face, or a face inside the widest widening (`AttackRequest` gains `critical_from: Option<(u8, source)>`); `crit_damage(mode)` for `roll_dice_twice` (via `thunderforge-dice` rewrite) and `double_total`; outcome const `critical` and the reason facets in `records.rs`; wasm exports updated in `src/wasm.rs`; declare `combat.critical` (`natural: [20]`, `rangeFrom: "trait_data.critical_range"`, `damage: "roll_dice_twice"`) and `combat.advantage: "cancel"` in the 5e manifest, and `critical_range`/`critical_range_source` in its `trait_data` `data_types` (O1); T019 green.
- [X] T028 [US1] `crates/thunderforge-server/src/actor_conditions.rs`: rows with `source_key` and `level`; `apply_pg(…, level)`, `clear_pg` on `manual` only; `effective_for_tokens_pg(conn, token_ids)` returning `EffectiveConditions` per token (one query); GraphQL `held` gains `sources`, `level`, `implied` in `graphql/actor_conditions.rs`; T021's condition cases green.
- [X] T029 [US1] Server attack path: in `crates/thunderforge-server/src/combat/attack_pg.rs` load both sides' effective conditions, call `conditions::modify` with the measured distance or `declaredWithinFeet` (new field on `AttackInput` in `graphql/types_attacks.rs` and `AttackRequest`), combine advantage per `combat.advantage`, write reasons as facets, push the `condition_forbids_*` and distance flags; in `attack_hit.rs` roll critical damage in the world's mode (`worlds.critical_damage`, else the pack's default); T020 green.
- [X] T030 [US1] Checks: `crates/thunderforge-server/src/graphql/mutations_roll_check.rs` `roll_check_impl` applies `modify` for `kinds: [check]` (penalty, advantage, auto_fail) with reasons as facets; T021 fully green.
- [X] T031 [US1] Facet labels: `condition:<id>:<effect>` facets render as "advantage: target is prone" / "disadvantage: poisoned" / "critical: paralyzed, within 5 feet" / "critical: natural 19 (range 19–20, from Improved Critical)" / "critical damage: doubled total" in `apps/web/src/components/world/RollResult.tsx` (label lookup from the system's conditions, no hard-coded names) with a vitest in `apps/web/src/components/world/__tests__/conditionFacets.test.ts` (test first, run red, keep the log).
- [X] T032 [US1] Attack flow and economy UI: `apps/web/src/components/world/PlayDock/AttackFlow/**` asks "within 5 feet?" only when the scene has no positions and a condition depends on distance (R11); flags `condition_forbids_*` shown like over-spend in `attackWarnings`/`budgetText`; movement budget shows the condition's speed (`combatantActions.ts`), flagged not refused.
  - Partly done (2026-12-22): the attack flow asks "How close is the target?" whenever the preview has no measured distance and there is a target (the client cannot see condition effects, so it does not test "a condition depends on distance"); `condition_forbids_*`, `distance_declared` and `distance_unknown` read in the attack log and flow (`attackText.ts`). Finished (2026-12-22, on `126-on-main`): the movement budget is the speed under the creature's conditions (`thunderforge_rules::conditions::speed` in `combat/budget_pg.rs`), and `TurnBudget.movementReasons` names the conditions that changed it; the tracker's movement pip says them ("Move 20/20 ft · exhaustion", `budgetText.ts`), and a move past it stays a debt, never refused. The budget lives in `budgetText.ts`/`CombatantBudget.tsx`, not `combatantActions.ts`. Red logs `red/T032-server.log`, `red/T032-web.log`. Attack facets now carry the side (`condition:<id>:<effect>:<attacker|target>`), read "advantage: target is prone" (`facetLabels.ts`, red log `red/T031-side.log`); checks keep three parts.
- [X] T033 [US1] Reminders (US1-6): when an attack, save or move involves a creature whose condition has `ruling` items, the roll card and the attack flow show those texts (`apps/web/src/components/rules/ConditionReminders.tsx`, used by `AttackFlow` and `RollResult`).
- [X] T034 [US1] Levels on the board and sheet: `ConditionsDialog.tsx` gets a level stepper for levelled conditions; `crates/thunderforge-engine/src/plugins/condition_markers.rs` draws the level as a badge on the marker (wasm32 check); the 5e sheet shows held conditions with level and source (`packs/systems/dnd5e/web/src/sheet/`).
  - Partly done (2026-12-22): the level stepper and "From X" in `ConditionsDialog.tsx`; the engine draws one pip per level on the marker (`condition_markers.rs`, test first, red log `red/T034-engine.log`). Finished (2026-12-22, on `126-on-main`): `ActorSheetProps.conditions` (`apps/web/src/host/index.ts`) hands a sheet the held conditions — name, level, and the conditions implying it — built by `components/rules/sheetConditions.ts` from the character's token in the world store; the play dock's sheet passes them, and the 5e sheet shows them (`sheet/HeldConditions.tsx`), fetching nothing. The actor page has no token to read, so it passes none. Red log `red/T034-sheet.log`.
- [X] T035 [US1] Critical range and damage mode (O1, FR-007, FR-008): the server attack path reads the attacker's widening from the field `combat.critical.rangeFrom` names and the ability's or item's `rules.critical` (T009) into `AttackRequest.critical_from` (widest wins); `updateWorldCriticalDamage` and `World.criticalDamage` in `crates/thunderforge-server/src/graphql/mutations_attacks.rs` beside `updateWorldAutoApplyNpcDamage` (and its play-pause gating in `play_pause_surface_gated.rs` as that one has) (GM only, `NO_CRITICALS` without a declared `combat.critical`); `updateWorldCriticalDamage` in `NOT_EXPOSED` with reason R7 in `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs` (a world setup switch, Constitution VIII 1.10.0); web: a "Critical damage" choice (Roll the dice twice — default / Double the rolled total) in `apps/web/src/components/campaign/CampaignSettingsPanel.tsx` beside NPC auto-apply, shown only when the system declares criticals, API in `apps/web/src/api/attacks.ts`; the 5e sheet's critical range and its source fields (`packs/systems/dnd5e/web/src/sheet/`); T023 green.
- [X] T036 [US1] Proof: T022 and T024 green with `pnpm e2e:rules --only=rules-conditions,rules-criticals` plus neighbours `combat-attack`, `system-conditions`, `genie-conditions`; record result and wall time here.
  - 2026-12-22: `node ./scripts/e2e-parallel.mjs --shards=1 --only=rules-conditions,rules-criticals,combat-attack,system-conditions,genie-conditions` (one worker, `THUNDERFORGE_DISABLE_AUTH_RATE_LIMIT=1`): 5 passed, 1 failed (rules-conditions: a goblin without a challenge rating had no saves), 1 skipped (the US3 Petrified resistance fixme), 2.1 min of tests. After the fixture fix, rules-conditions alone: 1 passed, 1 skipped, 26.1 s.

**Checkpoint**: US1 independently demonstrable.

## Phase 4: User Story 2 — A saving throw resolves (P1)

**Goal**: an entry declaring a save is resolved per target on the server and its outcome offered; repeated saves at end of turn; concentration; players may roll their own.

**Independent test**: Hold Person (Wis DC 15) on a bandit → Wis save, Paralyzed offered on failure, taken → within-5-ft hits crit, end-of-turn repeat save, success offers the ending.

### Tests first

- [ ] T037 [P] [US2] Test first: `crates/thunderforge-rules/src/saves_tests.rs`: DC fixed and from caster field; modifier from declared save check, fallback to ability modifier, `needs_modifier` with neither; `auto_fail` from Paralyzed on Dex; advantage from Restrained-on-Dex reason; outcomes full/half/none and conditions; condition immunity drops the condition with reason `immune_condition:<id>`; concentration DC `max(10, damage/2) ≤ 30`. Run it red, keep the log.
- [ ] T038 [P] [US2] Test first: `crates/thunderforge-server/src/combat/save_tests.rs` (register in `combat/mod.rs`): `callForSave` with Hold Person on one bandit records a `world_saves` row and, on failure, a `condition` offer to the bandit's controller; three targets with half-damage area → three saves and three damage offers in one action (US2-4); a GM resolves on behalf (spec 046 FR-009); NPC auto-apply applies condition offers (FR-041); visibility follows the cause, GM-only rolls stay hidden from players (FR-014); a save whose outcome has only `ruling` text records the roll and no offer, with the text (US2-5); a target with no save check and no ability score is `needs_modifier` until a GM answers (edge case); a standing save modifier without condition text applies with its reason and one with condition text ("against spells") is only a reminder (US2-6); non-controller refused. Run it red, keep the log.
- [ ] T039 [P] [US2] Test first: same module, `players_roll_saves`: with the world column on, a PC target's save is `awaiting_roll`; `rollSave` by its controller rolls it and offers the outcome; a stranger is refused; the NPC in the same action is rolled at once (US2-2). Run it red, keep the log.
- [ ] T040 [P] [US2] Test first: `crates/thunderforge-server/src/combat/effects_tests.rs`: taking the Paralyzed offer starts nothing new but its row carries the effect's `source_key`; `advanceTurn` past the bandit's turn rolls the repeat save (scripted dice) and a success offers `condition_end`; an effect with `until: end_of_next_turn` ends at that boundary on its own (O2: `ended_reason = duration`, `EFFECT_CHANGED` emitted, a log entry naming the effect, no offer) and removes its conditions; ending an effect marks pending repeat saves `not_rolled` (edge case); damage taken by a concentrating caster rolls a concentration save and failure offers `effect_end`; Incapacitated on the caster offers `effect_end`; a new concentration effect ends the old with `concentration_replaced`. Run it red, keep the log.
- [ ] T041 [P] [US2] Test first: `crates/thunderforge-server/src/combat/save_perf_tests.rs`: `callForSave` against 8 targets with damage and a condition completes with all offers in < 1 s on the checkout stack (SC-006); the test prints the time. Run it red (no mutation yet), keep the log.
- [ ] T042 [P] [US2] Test first: `apps/web/e2e/rules-saves.spec.ts`: the Independent Test end to end (cast, save card visible to both, offer, take, crit within 5 ft, end-turn repeat, success ends), a player rolling their own save from the prompt with the setting on, and an effect lasting "until the end of your next turn" ending on its own at that boundary with the play log (`AttackLog`) reading "{effect} ended (its duration ran out)" and no offer (FR-005, O2). Run it red, keep the log.

### Implementation

- [ ] T043 [US2] `crates/thunderforge-rules/src/saves.rs`: `dc()`, `modifier_source()` (declared check, ability fallback, standing modifiers from `modifiersFrom`), `judge_save()`, `outcomes()` (including condition immunity) and `concentration_dc()`; declare `combat.saves` in `packs/systems/dnd5e/system.json`; T037 green.
- [ ] T044 [US2] Entry rules on the server: `rules` read/write on abilities and items (`crates/thunderforge-server/src/graphql/rules.rs`): `setAbilityRules`, `setItemRules` validating `RulesBlock` against the world's system; `damage_type` setters for effects; MCP tags per contracts/graphql.md; `world:read` `rules` field on the types.
- [ ] T045 [US2] Spec 122 bridge: when an actor link's `attack` JSON carries `save_dc`/`save_ability` (`packs/systems/dnd5e/server/src/sheet_import.rs` `spell_saves()`), the adopted ability gets a `rules.save` with `dc.fixed` and `ability`, outcome `ruling` until text phrases say more; a test in `sheet_import` tests (test first, run red, keep the log).
- [ ] T046 [US2] `crates/thunderforge-server/src/combat/save_pg.rs`: `call_for_save_pg` (one transaction: load caster, entry rules, targets' effective conditions and traits, roll via `thunderforge-dice` with the server RNG, insert `world_saves`, build outcomes, `insert_offer_pg` with new kinds, start a `world_active_effects` row when the entry has concentration, duration or repeat, emit `SAVE_MADE`/`OFFER_CHANGED`/`EFFECT_CHANGED`, count telemetry); `roll_save_pg`; `answer_save_modifier_pg`; T038 and T039 green.
- [ ] T047 [US2] `crates/thunderforge-server/src/combat/offers.rs` and `records.rs`: `resolve_offer_pg` handles `condition` (insert row with `source_key`), `condition_end` (delete that row), `effect_end` (end effect, remove its rows); `pending_offers_pg` and redaction (`combat/redaction.rs`) include the new kinds and the save summary; telemetry `thunderforge.offers` on made/taken/declined/applied.
- [ ] T048 [US2] `crates/thunderforge-server/src/combat/effects_pg.rs`: `turn_boundary_pg(conn, combat, ended, started)` called from `advance_turn_impl` in `graphql/mutations_combat.rs` in the same transaction (repeat saves; durations end on their own with a log entry naming the effect, O2); concentration save hooked into damage settlement (`attack_hit.rs` `settle_hit_pg` and `resolve_offer_pg` for taken damage) and into effective Incapacitated; `end_effect_pg` with reasons; `endActiveEffect` mutation; T040 green.
- [ ] T049 [US2] GraphQL in `crates/thunderforge-server/src/graphql/mutations_saves.rs` (new; register in the schema): `callForSave`, `rollSave`, `answerSaveModifier`, `endActiveEffect`, `updateWorldPlayersRollSaves`; `sceneSaves` query; `Offer` and `Attack` type additions per contracts/graphql.md; error codes fixed.
- [ ] T050 [US2] MCP classification in `crates/thunderforge-server/src/graphql/mcp_surface_tables.rs`: `callForSave`, `rollSave`, `answerSaveModifier`, `endActiveEffect`, `sceneSaves` in `NOT_EXPOSED` (R0/R5) and `TABLE_RUNNING`; `updateWorldPlayersRollSaves` R7; `setAbilityRules`/`setItemRules`/damage-type setters tagged; `mcp_surface_tests` and `apps/thunderforge/src/mcp_surface_tests.rs` green.
- [ ] T051 [US2] T041 green; if not, profile the per-target queries (batch the effective-conditions and traits loads) until it is; record the time here.
- [ ] T052 [US2] Web: `apps/web/src/api/saves.ts`; `apps/web/src/components/world/PlayDock/SaveFlow/**` (pick entry with a save or ad-hoc for GMs, pick targets, visibility; shows each save's total, DC, reasons); `OfferPrompt/**` renders `condition`, `condition_end`, `effect_end` offers and the save summary; a "Roll your save" prompt for `awaiting_roll`; GM prompt for `needs_modifier`; active effects listed in `CombatPanel.tsx` with an End button; an effect that ends on its own appears in the play log (`apps/web/src/components/world/PlayDock/AttackLog/**`) naming the effect and the reason (FR-005, O2); the world store sync handles codes 50/51 (`apps/web/src/engine/world/sync/playPanels.ts`).
- [ ] T053 [US2] Setting: `players_roll_saves` checkbox in `apps/web/src/components/campaign/CampaignSettingsPanel.tsx` beside NPC auto-apply, API in `apps/web/src/api/attacks.ts` (or `saves.ts`).
- [ ] T054 [US2] Ability/item editors: a "Saving throw" section (ability, DC fixed/from caster, on fail/on success, repeat, concentration, duration), damage type per damage effect, and a "Critical range" field (lowest natural roll that crits, with its source) for abilities and items with an attack (`rules.critical`, FR-007; the app path for `setAbilityRules`/`setItemRules`' widening, Constitution VIII), in the existing ability and item editors under `apps/web/src/pages/world/` (find the editors used by `setAbilityAttack`).
- [ ] T055 [US2] Proof: T042 green with `pnpm e2e:rules --only=rules-saves` plus neighbours `combat-hit-points`, `combat-turn-order`; record result and wall time here.

**Checkpoint**: US1 + US2 demonstrable; a failed save is worth something.

## Phase 5: User Story 4 — Every rules entry says how much of it runs (P1)

**Goal**: derived statuses everywhere, GM marks, coverage view, import review statuses, the SRD content shipped and gated.

**Independent test**: coverage view shows counts per kind; Web shows "runs partly — the area and the Restrained save run; difficult terrain needs a ruling" beside its text.

### Tests first

- [ ] T056 [P] [US4] Test first: `crates/thunderforge-rules/src/status_tests.rs`: runs only when every part is expressed and nothing guessed (FR-031); a `guessed` part → partly; text without `parts` → never runs; a reference the manifest does not declare → ruling (US4-4); a condition with `ruling` items → partly; GM mark → ruling with `markedByGm`, never raises (FR-032); coverage sums and missing-kind ranking. Run it red, keep the log.
- [ ] T057 [P] [US4] Test first: `crates/thunderforge-content/src/phrases_tests.rs`: whole-sentence template matching with slots from the manifest's vocabularies; partial matches never match; each SRD 5.2.1 save/trait sentence form in contracts/pack-manifest.md yields its fragment; an unmatched sentence becomes an unexpressed part with its `missingKind`; creature trait lines split into damage types and conditions, an unknown word making the creature partly. Sentences are taken from the official SRD text in `research/` and pasted into the test as fixtures with their page (CC-BY-4.0, attribution in the file header). Run it red, keep the log.
- [ ] T058 [P] [US4] Test first: `crates/thunderforge-server/src/rules/coverage_tests.rs`: `worldRulesCoverage` counts spells, monster abilities (abilities on non-player actors), items and conditions per R14, counts GM marks separately, ranks missing kinds; players are refused; `setRulesMark` emits `RULES_MARK_CHANGED`. Run it red, keep the log.
- [ ] T059 [P] [US4] Test first: `apps/web/e2e/rules-coverage.spec.ts`: the Independent Test (coverage page counts; Web's status, unexpressed part and text); the page answers in under 10 s on a world seeded with the SRD spells and creatures, timed and annotated (SC-005); a GM marks an entry and the page shows it counted separately; `book-import-review` flow shows each entry's status before keeping (FR-035). Run it red, keep the log.

### Implementation

- [ ] T060 [US4] `crates/thunderforge-rules/src/status.rs`: `of(entry, manifest, mark) -> RulesStatus`, `coverage(entries) -> Coverage`; wasm export; T056 green.
- [ ] T061 [US4] `crates/thunderforge-content/src/phrases.rs`: the `rulesPhrases` reader producing `RulesBlock` with `parts`; creature trait fields added to the 5e `creature` content pattern (`Resistances`, `Vulnerabilities`, `Immunities`) in `packs/systems/dnd5e/system.json`, plus the 5e `rulesPhrases` of contracts/pack-manifest.md; T057 green.
- [ ] T062 [US4] Server: `crates/thunderforge-server/src/rules/{status,coverage,marks}.rs` and resolvers in `graphql/rules.rs`: `rulesStatus` fields on `WorldAbility`, `WorldItem`, `CompendiumEntry`, `SystemCondition`; `worldRulesCoverage` (GM); `setRulesMark`/`clearRulesMark`; telemetry `thunderforge.rules_coverage` when coverage is computed; MCP tags per contracts/graphql.md; T058 green.
- [ ] T063 [US4] Import: `createCompendiumFromImport` stores each entry's `rules` from the reader (`crates/thunderforge-server/src/graphql/mutations_compendium.rs`), re-validated on the server; `apps/web/src/components/import/BookReview.tsx` shows each entry's status (wasm `status::of`) before keeping.
- [ ] T064 [US4] Web: `apps/web/src/components/rules/RulesStatusBadge.tsx` (status, unexpressed parts, source page, "Needs a ruling" mark for GMs) on ability, item, compendium entry and condition views and in the SaveFlow/AttackFlow; `apps/web/src/pages/world/rules/RulesCoveragePage.tsx` as a lazy route (React.lazy) under the world's navigation, GM only; `apps/web/src/api/rules.ts`; world store sync handles code 52.
- [ ] T065 [US4] Proof (partial): T059 green with `pnpm e2e:rules --only=rules-coverage` plus `book-import-review`; record here.

### SRD content and the gate (research R15, R16; owner decision O3)

- [ ] T066 [US4] Fetch the official SRD 5.2.1 PDF into `research/srd-5.2.1/` (gitignored) and record its SHA-256 in `docs/source_guidelines.md`'s 5e section; nothing from it is committed except generated data with attribution.
- [ ] T067 [US4] `scripts/srd/generate.mjs`: run the import reader path of `apps/web/src/services/bookImport.ts` (PDF lines → `thunderforge-content` wasm with the 5e manifest) over the PDF, and write `packs/systems/dnd5e/srd/spells.json` and `packs/systems/dnd5e/srd/creatures.json` with `source`, `licenseName: "CC-BY-4.0"`, the verbatim attribution (`legal.attributionText`), the PDF hash and `generatedBy`; merge the four trait arrays for the 16 creatures into `stat-blocks.json` by the same script (never by hand).
- [ ] T068 [US4] Test first: `packs/systems/dnd5e/server/src/srd_content_tests.rs`: both generated files parse, carry the attribution and hash, every entry's `rules` validates against the manifest, and `stat-blocks.json`'s trait arrays equal the generated creatures'. Run it red, keep the log.
- [ ] T069 [US4] Ship: compile `srd/*.json` into the 5e server crate (`include_str!`, as `stat_blocks.rs`), list generated creatures in `BestiaryDialog.tsx` and SRD spells in the abilities compendium, both loaded on the web side by dynamic import (`packs/systems/dnd5e/web/src/`), never in the initial bundle (FR-036; O3 decided: the whole SRD 5.2.1 ships); T068 green.
- [ ] T070 [US4] Test first: `packs/systems/dnd5e/server/src/rules_coverage_tests.rs` per contracts/coverage-json.md: compute statuses over conditions, SRD spells, monster abilities and creature traits; compare with `packs/systems/dnd5e/rules-coverage.json`; fail on any entry or share drop. Run it red (no baseline yet), keep the log.
- [ ] T071 [US4] `scripts/rules-coverage-metrics.mjs` (check / `--write`): runs T070's test, writes the baseline and `marketing/rules-coverage.json` in the marketing envelope with SC-002 and SC-003 percentages; commit the first baseline in its own commit; T070 green.
- [ ] T072 [US4] After T077 (US3's trait adjustment, needed for SC-003): reach SC-002 (≥ 80% of SRD save spells run or run partly) and SC-003 (≥ 95% of trait-bearing creatures applied) by adding phrases and reader fixes (T061), regenerating (T067) and raising the baseline (T071) — never by editing generated files; record the published numbers here.
- [ ] T073 [US4] Proof: `pnpm e2e:rules --only=rules-coverage,book-import-review` green after T069; record here.

**Checkpoint**: statuses and coverage are honest and gated.

## Phase 6: User Story 3 — Resistance, vulnerability and immunity (P2)

**Goal**: offered damage is adjusted per typed part with reasons; immune conditions never offered.

**Independent test**: fire elemental immune to fire and Poisoned: Fire Bolt offered 0 "immune to fire"; Poisoned never offered; troll vulnerable to fire takes double, shown.

### Tests first

- [ ] T074 [P] [US3] Test first: `crates/thunderforge-rules/src/traits_tests.rs`: immunity → 0; resistance halves rounding down (7 → 3); vulnerability doubles; resistance and vulnerability together → half then double; half-on-success then resistance (9 → 4 → 2); two parts adjusted separately; Petrified `resistAll`; untyped damage unadjusted with "untyped". Run it red, keep the log.
- [ ] T075 [P] [US3] Test first: `crates/thunderforge-server/src/combat/traits_tests.rs`: an attack with fire + slashing parts against a fire-resistant target offers `rolled_amount`, `amount` and `parts` with reasons; a save-imposed Poisoned against a Poisoned-immune target is not offered and the save's `reasons` say why (FR-021); taking the offer lands the adjusted amount; a GM may still decline (US3-5). Run it red, keep the log.
- [ ] T076 [P] [US3] Test first: `apps/web/e2e/rules-resistances.spec.ts`: the Independent Test with SRD creatures from the bestiary. Run it red, keep the log.

### Implementation

- [ ] T077 [US3] `crates/thunderforge-rules/src/traits.rs`: `adjust(parts, traits, conditions, rule, half_on_success) -> Vec<AdjustedPart>`; declare `combat.damageTraits` in the 5e manifest; T074 green.
- [ ] T078 [US3] Per-part damage in `crates/thunderforge-combat/src/attack.rs` (`damage_parts` replacing the joined `damage_source` for typed effects, critical doubling per part) and in `crates/thunderforge-server/src/combat/attack_hit.rs` and `save_pg.rs`: read the target's traits from the declared fields, adjust, write `rolled_amount`, `amount`, `parts`; immune conditions dropped with a reason; T075 green.
- [ ] T079 [US3] `OfferPrompt/**`: show rolled and applied amounts and each part's reason ("immune to fire", "resistant to slashing: 7 → 3"); the save card shows "not offered: immune to poisoned".
- [ ] T080 [US3] Proof: T076 green with `pnpm e2e:rules --only=rules-resistances` plus `combat-hit-points`; record here.

## Phase 7: Polish & cross-cutting

- [ ] T081 [P] User guide `docs/guides/rules-that-act.md`: what conditions do, calling saves, players rolling their own, statuses and what "runs partly" means, the coverage page, marking "needs a ruling". README one line; CONTRIBUTING: how a system declares effects and phrases, the coverage gate and how to raise its baseline.
- [ ] T082 [P] Telemetry disclosure: add saves, offers and coverage shares to `docs/guides/telemetry.md` and the landing's/demo's **What we measure** lists (Constitution VII).
- [ ] T083 [P] MVP.md: Phase 5 conditions/spells lines updated (conditions act; saves resolve; resistances apply) with the coverage numbers quoted from `marketing/rules-coverage.json`; `apps/landing/src/sections/Numbers.tsx` reads that file if the owner wants it shown.
- [ ] T084 [P] Demo: the demo's combat backend (`apps/demo/src/backend/handlers/`) uses the wasm exports for conditions and criticals so the demo's attacks behave like the app's; its tests stay green.
- [ ] T085 Edge cases sweep, each with a test in the module named (test first, run red, keep the log): a condition from two sources removed by one stays (`actor_conditions_tests`); a duration outside a turn order is shown and ended by people (`effects_tests`); a save from a lost-concentration effect is not rolled (`effects_tests`); an imported creature with unreadable trait prose is "runs partly" naming the text (`phrases_tests`).
- [ ] T086 Run `quickstart.md` top to bottom; fix what it finds.
- [ ] T087 `pnpm verify` (rustfmt, clippy, prettier, eslint) and `make lint` (host + wasm) fixing only what this feature added; `cargo check --target wasm32-unknown-unknown -p thunderforge-rules -p thunderforge-content -p thunderforge-combat -p thunderforge-engine`; `tsc --noEmit` for apps/web.
- [ ] T088 Proof: `pnpm e2e:rules` alone with `--record-durations`, grep the log for ✘, record the result and wall time here.
- [ ] T089 Batch-end gate (main session only): `make ci`, then `pnpm e2e:combat` and `pnpm e2e:game-systems` (the migrations change shared combat and condition tables); record results here. Not the full suite.
- [ ] T090 Check the owner's decisions O1–O4 (recorded 2026-12-21 in research.md and spec Clarifications) are built as recorded: O1 critical range, widenings and world damage mode (T027, T029, T035); O2 durations end on their own with a log entry (T048); O3 the whole SRD ships (T069); O4 (T093). If the owner has since objected to O2's default, apply the change and its test.
- [ ] T091 Review both MCP directions against contracts/graphql.md's parity table (Constitution VIII: "Review checks both directions"); note any gap in this file.
- [ ] T092 Build hygiene: run `make gc` at the end of the batch.
- [ ] T093 O4: constitution 1.10.0 (amended 2026-12-21) names running the table and world setup switches as VIII exception kinds. At review, confirm every app-only field this spec adds is one of them and named in FR-043: `callForSave`, `rollSave`, `answerSaveModifier`, `endActiveEffect`, `sceneSaves` (`TABLE_RUNNING`), `updateWorldPlayersRollSaves` and `updateWorldCriticalDamage` (`NOT_EXPOSED` R7), and that the plan's Constitution Check cites 1.10.0 with no Complexity Tracking row for VIII.
- [ ] T094 SC-004: `scripts/rules-coverage-metrics.mjs --sample 50` draws a seeded random 50 of the shipped entries whose status is "runs" and writes `specs/126-rules-that-act/sc-004-review.md` (each entry's SRD text beside its data and what the engine does) for the owner's review; record the owner's verdict there; any entry found wrong becomes a failing test (run red, keep the log) and its status drops until fixed.

## Dependencies & Execution Order

- **Setup (T001–T004)** → **Foundational (T005–T016)** → stories.
- **US1 (T017–T036)** first: conditions are what saves impose and what modify saves.
- **US2 (T037–T055)** depends on US1's `effective`/`modify` (T025, T028) and the offer kinds (T012).
- **US4 (T056–T073)** depends on Foundational only for status and coverage (T056–T065); the SRD content and gate (T066–T073) need US2's save blocks (T043–T044) to measure saves meaningfully and US3's traits for SC-003 (T077) before T072 can reach its targets.
- **US3 (T074–T080)** depends on US2's save path (T046) for half damage and condition immunity on saves; attack-only resistance needs only Foundational + T027.
- **Polish (T081–T094)** after the stories wanted.

### Within each story

Tests first, each run red with its log kept, then the pure crate, then the
server, then the web, then the slice proof.

## Parallel examples

```text
US1 tests together: T017 (rules crate), T018 (5e pack), T019 (combat crate), T020 (server attack), T021 (server conditions), T022 (e2e), T023 (server criticals), T024 (e2e criticals)
US2 tests together: T037, T038, T039, T040, T041, T042
US4 tests together: T056, T057, T058, T059
US3 tests together: T074, T075, T076
Polish docs together: T081, T082, T083, T084
```

## Implementation strategy

1. **MVP = US1**: conditions act on attacks and checks with reasons; ships
   value alone (Prone, Poisoned, Paralyzed at the table).
2. **US2**: saves and offers; Hold Person works end to end.
3. **US4**: statuses, coverage and the SRD gate; progress becomes measured.
4. **US3**: resistances, finishing SC-003.
5. Batch-end gate once (T089), on the combined branch.
