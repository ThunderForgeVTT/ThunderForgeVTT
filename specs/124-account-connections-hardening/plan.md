# Implementation Plan: A Person's Connections Are Theirs Alone

**Branch**: `124-account-connections-hardening` | **Date**: 2026-12-20 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/124-account-connections-hardening/spec.md`

## Summary

Prove, path by path, that an account connection (assistant, local AI suite,
D&D Beyond identity and saved sign-in, and the Discord link once spec 123
lands) serves only its owner, and close the gaps the inventory found
([research.md](research.md)). No path today lets one person use another's
connection; the work is in timing (a revoked assistant kept for up to 5 s by
the grant cache; a revoked worker key still claiming during a long-poll),
in answers (assistant tools answer "not yours" differently from "doesn't
exist" for job ids), in administrator visibility (prompts readable without
a report), in a missing record of refusals, and in tests. The contract
[contracts/connection-paths.md](contracts/connection-paths.md) is the
checklist every path must pass.

## Technical Context

**Language/Version**: Rust (workspace edition, stable), TypeScript for the
one UI touch (administrator generation view)

**Primary Dependencies**: Axum, async-graphql, rmcp (assistant surface),
sqlx (PostgreSQL), the existing `PgListener` wake connection

**Storage**: PostgreSQL; one new table `connection_refusals`
([data-model.md](data-model.md))

**Testing**: `cargo test` through `make test-rust STACK=checkout` (server
tests against the checkout's own stack); `pnpm e2e:connections` for the
Connections page slice

**Target Platform**: the ThunderForge server (Linux container), web app

**Project Type**: web service + web app (existing monorepo)

**Performance Goals**: revoking or ending a connection stops every use
within 1 s on every server process (SC-004); assistant tool calls keep
their cached-grant cost (no extra database read per call)

**Constraints**: no new LISTEN connection (AGENTS.md: one per process);
refusal records never hold the target id; telemetry counts only
(Constitution VII)

**Scale/Scope**: ~45 paths across 3 kinds today (+ spec 123's Discord
paths when they land); 9 fixes (R1–R9); ~13 missing test families (R13)

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Check | Status |
|---|---|---|
| I. ECS owns simulation, React owns chrome | No engine or board change | ✓ n/a |
| II. Plugin-modular engine | No engine change | ✓ n/a |
| III. Ownership & authorization at the data boundary | The spec's whole subject: owner checks move into the queries themselves (claim, reach lookups) rather than after them | ✓ strengthens |
| IV. Real ADRs and specs before divergent implementation | Spec 124 written and clarified; administrator prompt access changes spec 112 by the owner's decision, recorded in both | ✓ |
| V. Verify before claiming done | Each fix has a test that failed first (FR-008) | ✓ |
| VI. Every feature proven by its own slice | Server tests per contract row; `pnpm e2e:connections` slice for the page | ✓ |
| VII. Telemetry on, anonymous | Refusals counted by kind and path only; no ids, no targets | ✓ |
| VIII. Assistants and the app do the same things | Reporting a picture: an app action and an assistant tool. Handling reports: administrator page and GraphQL, no assistant tool (FR-012, intended exception, as for every administrator field); the generation view changes in both GraphQL and its page | ✓ |

**Post-design re-check**: unchanged; the one new table holds no target and
no credential; the notification reuses the existing listener.

## Project Structure

### Documentation (this feature)

```text
specs/124-account-connections-hardening/
├── spec.md
├── plan.md              # this file
├── research.md          # inventory and decisions R1–R13
├── data-model.md        # connection_refusals; behaviour changes
├── quickstart.md        # how to prove it
├── contracts/
│   └── connection-paths.md   # every path × four probes
└── checklists/
    └── requirements.md
```

### Source Code (repository root)

```text
crates/thunderforge-server/
├── migrations/                       # connection_refusals
├── src/connection_refusals.rs        # record + rate-limit helper (new)
├── src/mcp/
│   ├── grant.rs                      # forget on ending (R1)
│   ├── ending.rs                     # call forget + notify (R1)
│   ├── reach.rs                      # owner-scoped job lookups (R4)
│   └── oauth/store_pg.rs             # client check before reuse (R8)
├── src/network/listener.rs           # second channel on the same listener (R1)
├── src/graphql/assistants.rs         # field-level checks (R9)
├── src/image_generation/
│   ├── worker_routes.rs              # claim requires live key (R2)
│   ├── worker_keys.rs                # standing check; disable revokes (R7)
│   ├── accept.rs                     # own_job before guard (R6)
│   └── graphql.rs                    # admin record needs a case (R3)
├── src/moderation/standing.rs        # disable revokes keys (R7)
├── src/dndbeyond/                    # tests only (R10)
└── src/**/connection_paths_tests.rs  # contract probes (R13)

apps/web/src/pages/admin/             # generation view: counts; prompt only in a case (R3)
```

**Structure Decision**: all changes sit in the existing server crate and
the existing admin page; the contract tests live beside each module, with
one `connection_paths_tests.rs` per kind gathering its probes.

## Complexity Tracking

None: no principle is bent.
