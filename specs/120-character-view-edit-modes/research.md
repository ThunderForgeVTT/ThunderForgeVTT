# Research: Character View and Edit Modes

## R1. Where Markdown for sheet text is rendered

- **Decision**: in the browser, with `marked`, raw HTML escaped by the
  renderer, link and image targets filtered, and DOMPurify run over the
  result when a DOM is present. Loaded with `React.lazy` so the parser is a
  chunk fetched only when sheet text is shown.
- **Rationale**: sheet text lives in system data slots (`trait_data.notes`,
  persona fields, a Roll for Shoes `description`), which the server stores
  as plain values and does not render. `marked` and `dompurify` already ship
  in `apps/web` (session notes). Escaping HTML at the renderer makes the
  guarantee hold without a DOM (unit tests run in node); DOMPurify is defence
  in depth in the browser.
- **Alternatives**: server rendering (comrak, as descriptions): needs a new
  resolver per slot and system, a schema change, for text only its owner and
  table read; rejected as out of proportion. DOMPurify alone: allows benign
  HTML through, which the spec forbids, and cannot be unit-tested in node.

## R2. Images in sheet Markdown

- **Decision**: an image renders as a link to the image, labelled with its
  alt text, never as an `<img>`.
- **Rationale**: an external image is fetched on view by every reader, a
  tracking pixel aimed at the table. Portraits have their own panel.

## R3. Modes: addresses or state

- **Decision**: keep `/view` and `/edit` addresses; the mode control
  navigates between them, preserving `?from=players`.
- **Rationale**: links, the back button, and every existing test that opens
  `/edit` keep working; the server-side permission redirect stays as is.

## R4. Where the Game Master's switches live

- **Decision**: one "Game Master" panel, both modes, at the end of the rail;
  each switch keeps its test id.
- **Rationale**: table switches are not character content; hiding an NPC
  should not need edit mode. Six e2e specs use these switches on the view
  address.

## R5. Upload only in edit mode

- **Decision**: Upload sheet and the D&D Beyond controls move into edit mode's
  Sheet panel; the five specs that clicked them on `/view` open `/edit`.
- **Rationale**: the owner put the upload in edit mode. The Players screen's
  own import entry stays.

## R6. The post-import notice

- **Decision**: the import page passes its summary counts in router state on
  accept; the character page shows a dismissible notice from it and clears
  the state on dismiss.
- **Rationale**: nothing to store; a reload or another reader never sees it;
  the URL stays `/view` (existing tests assert it).

## R7. Empty 5e regions in view mode

- **Decision**: a pure function says which regions hold nothing; in view mode
  they are left out and named in one line, "Nothing recorded for: …".
  Identity, ability scores, combat and skills are always drawn.
- **Rationale**: a fighter's empty Spellcasting and Coins cards are a third
  of the sheet's height on a phone. Naming them keeps the hiding honest.

## R8. Layout across widths

- **Decision**: one column below `lg`; a 20rem rail beside the main column
  from `lg`; inside the main column, inventory beside abilities, and lore
  beside the log, once the column is `@5xl` (64rem) wide. The 5e sheet keeps
  its own container-query columns.
- **Rationale**: at 1920–2560 px the main column holds 1500–2100 px; one
  long stack wastes it. Container queries keep the pairs single-column in
  narrower main columns (1280 px), where the rail takes its share.

## R9. When a sheet is "a different character" (US6)

- **Decision**: compare the review's name field (`actor.label`, its new value
  after any correction) with the actor's name, lower-cased with spaces
  trimmed and collapsed. Ask only when they differ and the actor was filled
  in: the plan says it is a re-import, or at least three of the plan's
  fields (the name aside) hold a value today.
- **Rationale**: the plan already carries both facts (`isReimport`, each
  field's `old`), so the rule needs no server change and is a pure function.
  A placeholder (spec 118's "ex") has nothing recorded and no history.
- **Alternatives**: asking the server for import history (a second request
  for what `isReimport` already says); a fixed share of fields (unstable
  across systems with few fields, such as Roll for Shoes).

## R10. Clearing the description on a file Replace (US6)

- **Decision**: the D&D Beyond job path uses its existing `clearDescription`;
  the file path calls `updateActor` with an empty description after the
  apply succeeds.
- **Rationale**: `applySheetImport` has no such argument; adding one is a
  schema and server change for one field. The import snapshot is taken
  before the apply and includes the description, so a rollback restores it
  either way.
- **Alternatives**: a new `clearDescription` argument on `applySheetImport`
  (cleaner, one write; deferred as a follow-up, not needed for the owner's
  behaviour).

## R11. The passage (US6)

- **Decision**: on success the review page lays a black layer over itself
  with the old name (about 700 ms), then navigates to the character with a
  `passage` in router state; the character page starts under the black
  layer showing the new name, which fades out (about 900 ms). The layer
  ignores pointer events while it fades out. With `prefers-reduced-motion:
  reduce`, no fade to black: the navigation is immediate and the character
  page cross-fades in 150 ms.
- **Rationale**: the death is the review's last moment, the birth the
  character page's first; the router state keeps it local to the person who
  replaced (FR-030) and survives no reload.

## R12. Play state the new sheet does not record (US6)

- **Found while proving US6**: most sheets leave current hit points blank.
  The reader marks such a value unread, the plan never offers it as kept in
  play, and naming it in `overwritePlayState` wrote nothing: Isolde's 5 hit
  points stayed on Brannoc.
- **Decision**: on a re-import the plan also lists `playStateTargets`, every
  play-state target the system declares (from its sheet mapping, so no
  system is named in shared code). A replacement names them all. On apply, a
  named play-state target that the sheet does not set has its top-level key
  taken off, so the system's default applies (5e: current hit points equal
  the maximum). Nested targets (`hit_dice_pools[].used`) are left as they
  are. The import's snapshot is taken first, so a rollback restores the old
  value.
- **Alternatives considered**: writing 5e's defaults from the client (names
  a system in shared code, refused by the registry check); a new
  `startFresh` switch on both apply paths (a second way to say the same
  thing as naming every target).
