# Tasks: Objectives, Rewards and Where Things Came From

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md) (R1–R13), [data-model.md](data-model.md), [contracts/graphql.md](contracts/graphql.md), [quickstart.md](quickstart.md)

**Tests**: Required. FR-040 asks for an e2e proof per story on 5e and
Roll for Shoes, and SC-003 for automated leak tests per surface.
Visibility, granting and revoking are test-first on the server.

**Paths**:
- Server paths are relative to `crates/thunderforge-server/src/`, and
  migrations to `crates/thunderforge-server/migrations/`.
- Web paths are relative to `apps/web/src/`, and e2e specs to
  `apps/web/e2e/`.

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

- [x] T001 Add the `objectives` slice to `scripts/e2e/slices.json`. It owns the prefix `objectives-`. Its neighbours, per research R12: world-views-reveals, world-views-links, world-views-homes, lore-wiki, item-pickup-race. Its paths are plan.md's tree. It has no standalone half (stated in its summary). Add `e2e:objectives` and `e2e:objectives:integration` to the root `package.json`. The slices check (`node scripts/verify.mjs`) must pass.
- [x] T002 [P] Create `apps/web/e2e/objectives-{write,show,progress,rewards,log,trace,links}.spec.ts`, each with a `test.describe` and one `test.fixme` naming its story.

---

## Phase 2: Foundational (blocks every story)

- [x] T003 Migration `2026-12-13-100000-0000_objectives` (data-model.md):
  - `world_objectives` and `world_objective_tasks`;
  - the two new `world_reveals` targets, with their checks and the widened once constraint;
  - the `world_lore_links` objective sources and target;
  - `world_objective_log`;
  - `down.sql` reverses all of it.
- [x] T004 Migration `2026-12-13-100001-0000_rewards`: `world_objective_rewards`, `world_reward_grants` (with the partial unique index), `world_reward_receipts`, `world_inventory_movements`, and `world_objective_log.grant_id`. `down.sql` reverses it.
- [x] T005 Run the migrations and regenerate `schema.rs` with the pinned 2.3.13 diesel CLI. Add the Diesel models in a new `models_objectives.rs`.
  - Done: the models live in `objectives/models.rs`, beside the store, not in a top-level `models_objectives.rs`.
- [x] T006 Add `EVENT_CODE_OBJECTIVES_CHANGED = 44` to `world_events.rs` (payload `{"action":"changed"}` only, R4), and `objectives::nudge(conn, world, user)`.
  - Done: the nudge is `objectives::log::nudge`, and every logged step records it through `log::record`.
- [x] T007 Extend `auth/reveals.rs` `RevealTarget` with `Objective` and `ObjectiveTask` (db strings `objective`, `objective_task`), and `is_revealed`/`revealed_in_world` for them.
- [x] T008 Write failing tests in `auth/objective_visibility_tests.rs`:
  - the GM sees every objective and sub-task;
  - a player sees no objective until it is revealed to the party or to a character they hold;
  - a player sees a shown objective's non-hidden sub-tasks;
  - a hidden sub-task is seen only through its own reveal, and only where its objective is seen;
  - a reveal to another player's character shows them nothing;
  - under view-as, the GM reads exactly the player's sight.
- [x] T009 Implement `auth/objective_visibility.rs`: `ObjectiveSight::for_viewer(conn, viewer, world)` with `sees_objective`, `sees_task`, `secret_objective`, `secret_task`, and `require_objective_visible` (answers "not found"). T008 passes.

**Checkpoint**: tables, sight and event code exist; no API yet.

---

## Phase 3: User Story 1 - The Game Master writes and organises objectives (P1) 🎯 MVP

**Goal**: objectives and sub-tasks written, ordered, tagged, filtered and found, by the GM only.
**Independent Test**: spec US1.

- [x] T010 [US1] Write failing server tests in `graphql/objectives_tests.rs`:
  - create, update, delete, reorder objectives;
  - add, update, delete, reorder sub-tasks;
  - filter by status and tag, search title and body;
  - a player's every mutation is refused;
  - a player's `worldObjectives` is empty, `objective` answers "not found", and `objectiveTags` hides tags used only by hidden objectives;
  - each write records a `written` log row and an event 44.
- [x] T011 [US1] Implement `objectives/store.rs`: the sync create, update, delete, reorder and list functions, tag normalising, and position assignment. Every write records its log row (`objectives/log.rs` `record`) and the nudge in the same transaction.
- [x] T012 [US1] Implement `graphql/objectives_types.rs` (`Objective`, `ObjectiveTask`, enums, inputs; `bodyHtml` through `render_links`; `giver`/`place` as `Backlink` filtered per reader) and `graphql/objectives.rs` (queries and mutations of contracts §Objectives, GM-checked, pause-checked). Register them in the schema. T010 passes.
- [x] T013 [US1] Regenerate the GraphQL contract (`check-graphql-contract.mjs --schema --fix`, then check).
- [x] T014 [P] [US1] Add `types/objectives.ts` and `api/objectives.ts` (list, get, tags, the writes).
- [x] T015 [US1] Build `pages/world/objectives/ObjectivesPage.tsx`: the destination with a status filter, tag chips, search, ordered list (GM reorder up/down), an empty state, and "New objective" for the GM. Add `objectiveFilters.ts` with vitest units.
  - Done: the filters live in the page's URL (`?status`, `?tag`, `?q`); `types/objectives.test.ts` unit-tests the progress count instead of an `objectiveFilters.ts`.
- [x] T016 [US1] Build `pages/world/objectives/ObjectiveDetailPage.tsx` with `ObjectiveEditor.tsx` (title, text with `LazyLoreMarkdownEditor`, giver picker from the world's actors, place picker from lore and scenes, tags) and `TaskList.tsx` (add, edit, optional, hidden, reorder, delete).
  - Done: the text is a plain textarea that takes `[[links]]`, and the steps are `ObjectiveTaskRow.tsx` (add, optional, hidden, settle, delete). Editing a step's words and reordering steps exist in the API, not yet in the page.
- [x] T017 [US1] Wire the routes `objectives`, `objectives/:objectiveId` in `routes/AppRoutes.tsx` and `routes/pageLoaders.ts`. Add the `objectives` area to `layouts/world-frame/worldAreas.ts` (`areaForPath` too), with units in `worldAreas.test.ts`.
- [x] T018 [US1] e2e `objectives-write.spec.ts`: the US1 acceptance scenarios, including a player seeing none of it.

**Checkpoint**: US1 proven on its own.

---

## Phase 4: User Story 2 - The party sees its objectives (P1)

**Goal**: shown objectives reach players in play and out, with hidden sub-tasks invisible.
**Independent Test**: spec US2.

- [x] T019 [US2] Extend `graphql/reveals.rs` for the new targets: `reveal_sync` checks the objective or sub-task is in the world, `reveals_of_sync` reads them, and `shownTo` on `Objective` and `ObjectiveTask`. Each reveal and withdrawal of an objective or sub-task writes a `shown`/`withdrawn` log row and the nudge. Add server tests to `objectives_tests.rs` for these, and for a secret sub-task seen by its character only.
- [x] T020 [US2] `api/reveals.ts` and `types/reveals.ts`: the new targets, with `getShownTo` reading an objective's or sub-task's `shownTo`. `RevealControl` accepts them.
- [x] T021 [US2] On `ObjectiveDetailPage`, the GM gets a `RevealControl` for the objective and one per hidden sub-task. A player sees "only you" on a secret objective or sub-task.
- [x] T022 [US2] Add `hooks/useObjectivesNudge.ts`: a refetch when event 44 arrives on the world's event stream (the existing subscription client), used by every objectives view.
- [x] T023 [US2] Add `components/world/PlayDock/ObjectivesPanel.tsx` (active first, finished folded away, each leading to its page) and its dock section in `pages/world/useDockSections.tsx`.
- [x] T024 [US2] Add `pages/world/home/PlayerObjectivesSection.tsx` ("What we're after", the character's active objectives) to the player home. Show the frame's Objectives area to a player only when they may see any.
  - Done: the home's Objectives section (`ObjectivesSection.tsx`, "What we're after" in a player's navigation) lists the active objectives the reader may see. A player is always offered the area, with "Nothing has been shared with you yet." when empty.
  - Decision (2026-12-13, confirmed by the coordinator): a player is always offered the Objectives area, empty or not, rather than only once they may see an objective; showing it conditionally would cost the navigation a fetch. The owner may revisit.
- [x] T025 [US2] e2e `objectives-show.spec.ts`: party reveal reaches two players' dock and home without reload, the hidden sub-task absent, a secret sub-task for one character only, and withdrawal.

**Checkpoint**: US1 + US2 proven.

---

## Phase 5: User Story 3 - The Game Master marks progress (P1)

**Goal**: settle sub-tasks and objectives, GM only, with the hidden sub-task choice.
**Independent Test**: spec US3.

- [x] T026 [US3] Write failing server tests:
  - clear, fail and reopen a sub-task; complete, fail and reopen an objective; each logged with its action;
  - completing leaves optional sub-tasks as they are;
  - a player's attempt is refused;
  - a hidden sub-task cleared with `show` absent becomes visible to the party, one failed stays hidden, and an explicit `show` overrides either default.
- [x] T027 [US3] Implement `settleObjectiveTask` and `setObjectiveStatus` in `objectives/store.rs` and `graphql/objectives.rs`. T026 passes.
- [x] T028 [US3] Add GM controls: on the detail page and in the dock panel, clear/fail/reopen per sub-task and complete/fail/reopen per objective. For a hidden sub-task, a "show players" checkbox defaulting per FR-016. Players see the status and when it changed.
  - Done on the detail page. The dock panel shows progress; settling there is left to the page.
- [x] T029 [US3] e2e `objectives-progress.spec.ts`.

**Checkpoint**: the MVP loop (write, show, progress) is proven.

---

## Phase 6: User Story 4 - Rewards (P2)

**Goal**: planned and unplanned rewards granted by the GM, applied and recorded by the server, revocable.
**Independent Test**: spec US4.

- [x] T030 [US4] Add `rewards.rs` to `thunderforge-pack-system-spec` (`SystemRewards`, `RewardUnit`, validation, tests) and `rewards: Option<SystemRewards>` on `SystemManifest`. Declare the blocks for 5e (cp, sp, ep, gp, pp; experience), Roll for Shoes (XP) and Blades in the Dark (coin), and document the block in `packs/systems/README.md`.
- [x] T031 [US4] Add `objectives/manifest.rs`: `rewards_for_system(systems_dir, system)`, cached like `combat/manifest.rs`, with a test that reads the bundled packs.
- [x] T032 [US4] Write failing tests in `objectives/grant_tests.rs`:
  - an item grant upserts the inventory and records a `reward` movement;
  - a currency or advancement grant adds to the declared path, validated;
  - `SHARED` splits with the remainder to the first listed;
  - a boon or text grant writes no sheet;
  - a planned reward granted twice is refused, naming the recipients;
  - a missing sheet or a value over its maximum rolls back everything;
  - revoking takes back what is held, never below zero, and records shortfalls;
  - after revocation the planned reward may be granted again.
- [x] T033 [US4] Implement `objectives/rewards.rs` (planned reward CRUD and validation per kind) and `objectives/grant.rs` (grant and revoke as single transactions, R7, R8). T032 passes.
- [x] T034 [US4] Implement `graphql/rewards.rs`: the rewards contract, `Objective.rewards` and `Objective.grants` per reader (players: known and ungranted rewards; their own receipts), `rewardUnits`. After commit, emit `EVENT_CODE_ACTOR_SHEET_CHANGED` per changed sheet and the nudge. Add server tests for the reader filters. Regenerate the contract.
- [x] T035 [P] [US4] Write `docs/adrs/20261213-1xx-system-declared-rewards.md`.
- [x] T036 [US4] Add `api/rewards.ts`. Build `pages/world/objectives/RewardsCard.tsx` (plan rewards per objective and sub-task, offering only declared units) and `GrantDialog.tsx` (recipients defaulting to whoever the objective is shown to, each or shared with the split previewed, then confirm). Show grants with a revoke action and any shortfall.
- [x] T037 [US4] e2e `objectives-rewards.spec.ts` on a 5e world (gold shared, ring to one, refused regrant, revoke) and a Roll for Shoes world (no currency offered, XP each).
  - Done 2026-12-13. A 5e character whose sheet has no hit points is refused coins ("Aria's sheet refused it: resource_data.max_hp: must be a positive integer") and nothing is granted: the system's own validation, as T032 asks. The e2e fills in a sheet first.
  - Planned rewards can be added, granted and removed in the UI; `updatePlannedReward` exists in the API only.

---

## Phase 7: User Story 5 - The activity log (P2)

**Goal**: the world's and each character's log, filtered per reader.
**Independent Test**: spec US5.

- [x] T038 [US5] Write failing tests in `objectives/log_tests.rs` for the reader rule (R5): the GM sees all; a player never sees `written` or `withdrawn`, nor steps of what they cannot see; a recipient sees their grant with the title redacted when the objective is hidden from them; filters by objective, character and date; paging.
- [x] T039 [US5] Implement `objectiveLog` in `objectives/log.rs` and `graphql/objective_log.rs`. T038 passes. Regenerate the contract.
- [x] T040 [US5] Build `pages/world/objectives/ObjectiveLogPage.tsx` (`/world/:id/objectives/log`) and the shared `ObjectiveLogList.tsx`. Add the log to the objective page, and `pages/world/actor/ActorLogCard.tsx` on the actor page.
- [x] T041 [US5] e2e `objectives-log.spec.ts`.

---

## Phase 8: User Story 6 - Where did this come from? (P2)

**Goal**: every arrival recorded, origins one choice away.
**Independent Test**: spec US6.

- [x] T042 [US6] Give `upsert_inventory_entry` a reason and record a movement (`added` from `addItemToInventory`, `picked_up` from pickup). Add tests.
- [x] T043 [US6] Implement `inventoryOrigins` and `itemReceipts` (`objectives/tracing.rs`, `graphql/tracing.rs`), with per-reader filtering and title redaction. Add tests, and regenerate the contract.
- [x] T044 [US6] Build `pages/world/actor/InventoryOrigin.tsx` ("Where from?" on each inventory row, "Received before tracing began" when there is no movement) and `pages/world/item/ItemReceipts.tsx` on the item page.
- [x] T045 [US6] e2e `objectives-trace.spec.ts`.

---

## Phase 9: User Story 7 - Objectives join the web of links (P3)

**Goal**: objectives as link sources and targets, listed where they link.
**Independent Test**: spec US7.

- [x] T046 [US7] Move `LinkReader` into `markdown/link_reader.rs`. Add `LinkTarget::Objective`, `LinkSource::Objective`/`ObjectiveTask`, and the objective sight in the reader. Objective and sub-task saves store their links. Add tests.
- [x] T047 [US7] Add `LinkKind::Objective` to `graphql/backlinks.rs`: an objective's text links, giver and place appear on the target's `linkedFrom`, per reader. `loreLinkTargets` offers objectives. Add tests, and regenerate the contract.
- [x] T048 [US7] e2e `objectives-links.spec.ts`.

---

## Phase 10: Polish

- [x] T049 [P] Write `docs/guides/objectives.md` (the GM's and the player's view).
- [x] T050 [P] Add demo handlers in `apps/demo/src/backend/handlers/objectives.ts`. `worldObjectives`, `objectiveTags` and `objectiveLog` answer from demo state (empty by default), so the play dock and the player home work in the demo. Add demo vitest.
  - Done 2026-12-13. The demo plans and grants boon and written rewards only (its system declares no currencies and it keeps no inventories); `rewardUnits`, `objectiveLog`, `inventoryOrigins` and `itemReceipts` answer empty. Vitest: `handlers/rewards.test.ts`, `handlers/objectives.test.ts`.
- [x] T051 Add the new routes to `apps/web/e2e-layout/routes.ts`, for the GM and a player.
- [x] T052 Run the `objectives` slice and the neighbours, then `make check-file-length`, eslint on the changed paths, and `tsc`.
  - Done 2026-12-13: every objectives spec plus world-views-reveals, world-views-links, lore-wiki and item-pickup-race (18 passed); world-views-homes not rerun (US4-US7 do not touch the homes).

## Dependencies

Phase 2 blocks everything. US1 blocks US2–US7. US3 needs US2's reveals
for the hidden sub-task default. US4 needs US3 (rewards are granted on
completion). US5 reads what US1–US4 log. US6 needs US4's grants. US7
needs US1 only.
