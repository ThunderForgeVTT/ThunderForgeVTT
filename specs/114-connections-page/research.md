# Research: Connections Page

No item in the Technical Context was left as NEEDS CLARIFICATION. These are
the decisions the design rests on.

## R1. Sections, not tabs or sub-routes

- **Decision**: one scrolling page with a section per kind, each with its own
  `id` anchor (`#assistants`, `#local-ai`), and an in-page list of links to
  the sections shown.
- **Rationale**: two kinds today, and the point is to see everything at once
  (US1). Anchors give each old address an exact landing place (FR-006,
  FR-007). A phone scrolls one column naturally, so there is no tab strip to
  squeeze (US3).
- **Alternatives**: tabs (hide one kind while you look at the other, the
  opposite of "everything connected"); sub-routes
  `/settings/connections/assistants` (more routes, and the page would show
  one kind at a time again).

## R2. Move the bodies, do not rewrite them

- **Decision**: lift `AssistantsSettingsPage` and `LocalAiSuiteSettingsPage`'s
  bodies into `AssistantsSection` and `LocalAiSuitesSection` with the same
  hooks, api calls, confirmations and test ids. Only their outer `<main>`,
  `<h1>` and SEO move to the page; each section's heading becomes an `<h2>`.
- **Rationale**: FR-003 and FR-004 ask for exactly what the pages do today,
  and their e2e coverage keeps working once it points at the new address.
- **Alternatives**: a generic "connection card" shared by both kinds. That is
  premature: the two kinds show different things (scopes and calls against
  model and connected status). FR-014 asks for independent sections, not a
  shared card.

## R3. One list decides the sections

- **Decision**: `CONNECTION_KINDS` in `pages/user/connections/kinds.ts`, an
  ordered array of `{ anchor, title, description, flag, Section }` where
  `Section` is a `React.lazy` component. The page filters by
  `useFeatureFlag(kind.flag)` and renders the rest in order.
- **Rationale**: adding a kind is one entry and one section (SC-006). Lazy
  sections mean a switched-off kind loads no code and fetches nothing
  (FR-017).
- **Alternatives**: hard-coded JSX per kind. That is simpler today, but every
  new kind would edit the page, and the flag logic would spread through it.

## R4. Redirects

- **Decision**: `/settings/assistants` → `<Navigate to="/settings/connections#assistants" replace />`, and the same for `/settings/local-ai` → `#local-ai`, inside the existing `RequireAuthenticated` so a signed-out visitor signs in and returns to the redirect, which then lands on the section.
- **Rationale**: `replace` keeps Back from bouncing (FR-007). Doing it in the
  router needs no server change.
- **Scrolling**: the page, on mount and on a `hashchange`, scrolls the
  matching section into view and focuses its heading (`tabIndex=-1`). A hash
  naming a hidden kind shows the "switched off" note (FR-013).

## R5. Feature flags

- **Decision**: Assistants under `feature.ai_assistants`, local AI suites
  under `feature.image_generation`, both through `useFeatureFlag`. The web
  does not gate assistants today: the welcome card and the page show to
  everyone. This spec adds the gate (FR-005).
- **Rationale**: the owner's decision for spec 112 (no Local AI suite section
  when off), applied evenly. The server already refuses a switched-off kind:
  the `/mcp` mount refuses while assistants are off, and the worker routes
  answer `FEATURE_OFF`. So hiding a section hides nothing that could act.
- **Consent page**: `/connect/assistant` is not part of this page and is
  unchanged.

## R6. The menu entry and the welcome card

- **Decision**: add `{ label: "Connections", icon: "connections",
  onSelect: navigate("/settings/connections") }` directly above "Your
  account" in `AppHeader`'s `menuItems` (owner, 2026-12-17: "above the Your
  Account item ... with a nice connections logo"). The icon is a new
  `connections` name in `@thunderforge/ui`'s `FantasyIcon` set, mapped to
  lucide's `Cable` (two plugs joined), the library the menu's other icons
  already come from. `link` was rejected: it reads as a hyperlink. Not in the demo build: the menu's
  signed-in items are already absent there. The welcome page's two cards
  become one Connections card linking to the page, always shown to a
  signed-in person (FR-008). The page explains when no kind is offered.
- **Rationale**: SC-001, two interactions from anywhere.

## R7. Words

- **Decision**: change "Profile → Local AI suite" to "Profile → Connections"
  in:
  - `admission::NOT_CONNECTED_MESSAGE`;
  - the Generate button's "how to connect" hint, which now links to
    `/settings/connections#local-ai`;
  - `docs/guides/local-ai-suite.md`;
  - `docs/guides/ai-assistants.md` (both the assistants address and
    "Profile → Local AI suite").

  Check the README and the server tests that assert the message.
- **Rationale**: FR-009 and SC-004.

## R8. Proof

- **Decision**: a new slice `connections`, own prefix `connections-`, with
  neighbours `assistants-connect.spec.ts`, `image-generation-local-ai.spec.ts`,
  `image-generation-flag.spec.ts` (the specs that open the old pages),
  `anonymous-shell.spec.ts` and `demo-offered.spec.ts` (the menu). The
  slice's own spec covers the menu, both sections, both redirects, the flags
  and a 375 px pass.
- **Rationale**: Constitution VI. These are the smallest set crossing every
  seam: the menu, the welcome page, both kinds and the redirects.
