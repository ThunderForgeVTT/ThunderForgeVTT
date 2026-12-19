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
