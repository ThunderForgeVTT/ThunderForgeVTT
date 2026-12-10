# Data Model: Layout Fit Validation (spec 104)

Test-side data only; nothing here is stored by the product.

## Route coverage (`apps/web/e2e-layout/routes.ts`)

| Field | Type | Notes |
|-------|------|-------|
| `path` | string | As written in `AppRoutes.tsx`, nesting resolved (`/world/:id/scenes`) |
| `status` | `"covered" \| "excluded"` | |
| `reason` | string | Required when excluded |
| `host` | `"demo" \| "web"` | Where it renders (R1, R2) |
| `params` | record | Example values for `:id` and the rest, per content set |
| `roles` | `Role[]` | Roles whose layout differs: `signed-out`, `player`, `gm`, `operator` |
| `stream` | boolean | A section-stream page: mount every section first (R9) |
| `quick` | boolean | Part of the quick tier (false for engine routes, R7) |

Validation: every path parsed from `AppRoutes.tsx` appears exactly once; a
path here that the app no longer has fails as stale.

## Content set

`ordinary | stress | empty`.

- **ordinary**: the demo seed; the web fixtures' ordinary answers.
- **stress**: every name (world, NPC, item, lore title, scene, member,
  provider) at least 80 characters, at least one of each a single unbroken
  word; free text holding an unbreakable 200-character string; every list at
  least 50 rows.
- **empty**: every list empty, optional text absent.

## Screen

One render: `route` (or component fixture) × `width` × `theme` × `content` ×
`role`. Widths: 320, 390, 768, 1024, 1440, 2560, each with its device-class
height (568, 844, 1024, 768, 900, 1440). Theme: `light | dark`.

## Finding

| Field | Type |
|-------|------|
| `rule` | `sideways-scroll \| past-edge \| clipped-text \| overlap \| tap-size \| a11y \| under-pinned-chrome \| page-cap` |
| `screen` | Screen |
| `selector` | string: a unique CSS path, preferring `data-testid` |
| `box` | `{ x, y, width, height }` in CSS px |
| `other` | selector and box of the second element, for `overlap` |
| `detail` | string: axe rule id and message, or the measured excess |
| `screenshot` | path, the element outlined (failures only) |

## Known problem (`known-problems.json`)

| Field | Type | Notes |
|-------|------|-------|
| `route` | string | Route path; component suites have no record (FR-016a) |
| `rule` | Finding rule | |
| `selector` | string | Matched exactly |
| `width`, `theme`, `content`, `role` | optional | Narrow the match; absent means any |
| `reason` | string | Required, non-empty |

States: **matched** (finding reported as known) → **stale** (no finding
matched it in a run that covered its screens: fails the run) → removed.

## Component fixture (`packages/ui/src/<component>/<component>.fixtures.tsx`)

| Field | Type |
|-------|------|
| `component` | string, the export name |
| `inputs` | `{ ordinary, stress, empty }`, each a render function |
| `container` | optional width constraint the component is meant to live in (a card's column, a table cell) |

Validation: every export of `@thunderforge/ui` has a fixture file, or the
component suite fails naming it (FR-019b).
