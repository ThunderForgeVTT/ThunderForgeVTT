# Implementation Plan: Connections Page

**Branch**: `114-connections-page` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/114-connections-page/spec.md`

## Summary

One profile page, `/settings/connections`, gathers a person's outside
connections: their MCP assistants (spec 107) and their local AI suites (spec
112), each as a self-contained section, with room for more. The header menu
gains a Connections entry, the welcome page's two cards become one, and the
two old addresses redirect to their sections. The work is in the web app.
The server only changes one message's words, and the guides change theirs.

The approach moves the two existing pages' bodies into section components
unchanged in behaviour (`AssistantsSection`, `LocalAiSuitesSection`). A new
lazy page renders the sections a single list (`CONNECTION_KINDS`) offers,
filtered by each kind's feature flag. The old routes become `<Navigate
replace>` to `/settings/connections#<anchor>`.

## Technical Context

**Language/Version**: TypeScript 5 (React 19, Vite) in `apps/web`. Rust 1.100
(edition 2024) for one string in `crates/thunderforge-server`.

**Primary Dependencies**: React Router (routes and redirects),
`@thunderforge/ui` (Card, Button, Dropdown, Container), `useFeatureFlag`, and
the existing `api/assistants` and `api/imageGeneration` fetchers.

**Storage**: N/A. No schema, table or GraphQL change.

**Testing**: Playwright e2e in a new `connections` slice with the specs that
own the old pages as neighbours. Vitest for the kinds list and the anchor
resolution. A `packages/ui`-style layout case is not needed, because the
sections use existing primitives. Phone widths are checked in the slice's
own spec at 375 px.

**Target Platform**: The browser web app, desktop and phone widths.

**Project Type**: Web application (Rust server + React SPA). Only the SPA
changes in substance.

**Performance Goals**: The page and each section load only when visited and
shown (FR-017). There are no new requests beyond the two lists the old pages
fetched.

**Constraints**: Components never import the GraphQL client; the section
components use the existing api/hooks modules. The new page is `React.lazy`.
Phone widths of 375 px with no horizontal scroll, and touch targets of at
least 44 px.

**Scale/Scope**: About 8 web files touched or added, 1 server string, the
words in the local AI worker app and compose file that say where to connect,
3 guides plus CONTRIBUTING, 1 telemetry route list, and 1 slice entry.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Gate | Result |
| --- | --- | --- |
| I. ECS owns simulation | No canvas state involved | Pass (N/A) |
| II. Plugin-modular engine | No engine change | Pass (N/A) |
| III. Authorization at the data boundary | No mutation added; the existing revoke and create mutations keep their server-side checks (FR-016) | Pass |
| IV. Specs before divergence | This spec, plan and tasks land before code. No ADR is needed: no subsystem, dependency or ownership boundary changes | Pass |
| V. Verify before done | `tsc`, eslint, prettier, the server's `cargo check` for the string, and a run in a dev instance at desktop and phone widths | Pass (planned) |
| VI. Own slice | New `connections` slice (`connections-` prefix) with neighbours `assistants-connect`, `image-generation-local-ai`, `image-generation-flag`, `anonymous-shell` and `demo-offered`; `pnpm e2e:connections` | Pass (planned) |
| VII. Telemetry | Page views report route patterns from an allow-list: add `/settings/connections`. The old patterns stay, since they still render as redirects | Pass (planned) |

The project-wide rules also hold: a lazy page, no GraphQL client in
components, flags at runtime, and nothing that suggests an AI running a
game.

## Project Structure

### Documentation (this feature)

```text
specs/114-connections-page/
├── plan.md              # This file
├── research.md          # Phase 0
├── data-model.md        # Phase 1: the connection-kind list (client-side)
├── quickstart.md        # Phase 1: how to prove it
├── contracts/
│   └── ui.md            # Routes, anchors, test ids, words
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
apps/web/src/
├── pages/user/
│   ├── ConnectionsPage.tsx              # NEW: lazy page, renders CONNECTION_KINDS
│   ├── connections/
│   │   ├── kinds.ts                     # NEW: CONNECTION_KINDS, anchorFor(), kindForAnchor()
│   │   ├── kinds.test.ts                # NEW: Vitest
│   │   ├── AssistantsSection.tsx        # MOVED body of AssistantsSettingsPage
│   │   └── LocalAiSuitesSection.tsx     # MOVED body of LocalAiSuiteSettingsPage
│   ├── AssistantsSettingsPage.tsx       # REMOVED (route redirects)
│   ├── LocalAiSuiteSettingsPage.tsx     # REMOVED (route redirects)
│   └── WelcomePage.tsx                  # two cards → one Connections card
├── components/navigation/AppHeader.tsx  # menu: Connections entry
├── components/images/GenerateImageButton.tsx  # "how to connect" link and words
├── routes/AppRoutes.tsx + pageLoaders   # new route; old ones → <Navigate replace>
└── telemetry/routes.ts                  # add "/settings/connections"

apps/web/e2e/
├── connections-page.spec.ts             # NEW: menu, sections, redirects, flags, phone
├── assistants-connect.spec.ts           # updated selectors / URL
├── image-generation-local-ai.spec.ts    # updated URL
└── image-generation-flag.spec.ts        # updated URL and card

crates/thunderforge-server/src/image_generation/admission.rs  # NOT_CONNECTED_MESSAGE words
docs/guides/ai-assistants.md, docs/guides/local-ai-suite.md   # "Profile → Connections"
scripts/e2e/slices.json, package.json                          # connections slice
```

**Structure Decision**: This is a web application, and only `apps/web`
changes in substance. The sections live beside the page under
`pages/user/connections/`, so the page owns its kinds list and each section
can be added or removed alone (FR-014, US4).

## Complexity Tracking

No constitution violations. Nothing to justify.
