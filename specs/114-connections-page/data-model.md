# Data Model: Connections Page

No persisted data changes. Connections, keys, scopes and their rules stay as
specs 107 and 112 define them. The one new structure is client-side.

## ConnectionKind (web, `pages/user/connections/kinds.ts`)

| Field | Type | Meaning |
| --- | --- | --- |
| `anchor` | `"assistants" \| "local-ai"` (string union, grows with kinds) | The section's `id` and the address fragment. Unique. |
| `title` | string | The section heading ("Assistants", "Local AI suites"). |
| `description` | string | One sentence on what this kind does for the person, in the words the old pages used. It never describes an AI running a game. |
| `flag` | string | The feature flag key that offers the kind (`feature.ai_assistants`, `feature.image_generation`). |
| `Section` | lazy component | Lists, makes (where it applies) and disconnects connections of the kind. Takes no props. It fetches its own data through the existing api modules. |
| `legacyPath` | string | The old address that redirects here (`/settings/assistants`, `/settings/local-ai`). |

`CONNECTION_KINDS: readonly ConnectionKind[]` is ordered: Assistants, then
Local AI suites.

### Rules

- Anchors and legacy paths are unique (tested).
- `kindForAnchor(hash)` returns the kind for `#assistants` or `#local-ai`, and
  `null` for anything else (tested).
- The page shows `CONNECTION_KINDS.filter(k => flagOn(k.flag))` in order.
- A hash naming a kind whose flag is off produces the "switched off on this
  instance" note. A hash naming no kind is ignored.

## Existing entities (unchanged)

- **Assistant connection** (spec 107): client name, worlds and perspective,
  scopes, created and last used, recent calls. Revoked with
  `revokeAssistantConnection`.
- **Local AI key** (spec 112): name, connected, model label, last seen;
  created with `createLocalAiKey` (secret once), revoked with
  `revokeLocalAiKey`. At most five per person.
