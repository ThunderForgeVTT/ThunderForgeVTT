# Data Model: Character View and Edit Modes

No stored data changes. Two derived shapes:

## CharacterPageOffers (derived, `characterPage.ts`)

Input: `mode` (`view` | `edit`), `permission` (`VIEWER` | `EDITOR` |
`OWNER`), `isGm`.

| Field        | Rule                                                  |
|--------------|-------------------------------------------------------|
| `modeSwitch` | permission is above Viewer                            |
| `editable`   | `modeSwitch` and mode is `edit`                       |
| `sheetPanel` | `editable` (the panel then gates on the import switch, the system reading sheets, and the D&D Beyond switch) |
| `gmPanel`    | `isGm`                                                |
| `delete`     | `isGm` and mode is `view`                             |

## ImportSummary (derived, `importSummary.ts`)

From a `SheetImportPlan` and the play values chosen to overwrite.

| Field     | Counted as                                                              |
|-----------|-------------------------------------------------------------------------|
| `changed` | fields whose new value differs from the old, less play values kept      |
| `added`   | content not removed and not already linked                              |
| `removed` | content marked removed                                                  |
| `staged`  | content not removed, not the world's, and new to the character or differing |
| `kept`    | play values kept (not chosen to overwrite)                              |

Text: zero counts are left out; "Nothing changes" when all are zero. A first
import reads "The sheet writes …"; a re-import "This upload changes …".
