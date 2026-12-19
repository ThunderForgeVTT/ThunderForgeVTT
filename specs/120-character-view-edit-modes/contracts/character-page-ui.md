# UI Contract: the character page

Test ids the e2e specs and other surfaces rely on. Existing ids keep their
meaning; new ones are marked **new**.

## Page

| Test id                     | What                                                      |
|-----------------------------|-----------------------------------------------------------|
| `actor-view`                | the page                                                  |
| `actor-view-grid`           | rail + main grid (1 column below `lg`, 2 from `lg`)       |
| `actor-view-column-a`       | the rail                                                  |
| `actor-view-column-b`       | the main column (a size container)                        |
| `actor-header` **new**      | name, meta line, mode control, actions                    |
| `actor-meta` **new**        | "Player character · played by X · System"                 |
| `actor-mode-switch` **new** | `role="group"`, label "Mode"; absent for viewers           |
| `actor-mode-view` **new**   | button "View", `aria-pressed` when current                |
| `actor-mode-edit` **new**   | button "Edit", `aria-pressed` when current                |
| `actor-sheet-panel` **new** | edit mode only, when an import is possible                |
| `actor-bring-in-sheet`      | Upload sheet (now edit mode only; label "Upload sheet")   |
| `actor-dndbeyond`           | D&D Beyond link controls (now edit mode only)             |
| `actor-import-notice` **new** | after an accepted import; `actor-import-notice-dismiss` |
| `import-history`            | sheet history, both modes                                 |
| `actor-gm-panel` **new**    | the Game Master's switches, both modes                    |
| `actor-claim-block`, `actor-visibility-block`, `actor-unique-block`, `actor-art-lock-block` | unchanged, inside `actor-gm-panel` |

## Import review

| Test id                   | What                                         |
|---------------------------|----------------------------------------------|
| `sheet-import-summary` **new** | the count line above the fields; `data-changed`, `data-added`, `data-removed`, `data-staged`, `data-kept` |

## Host export for packs

`Markdown` from `@thunderforge/host`:

```ts
function Markdown(props: {
  text: string;
  testId?: string;
  className?: string;
}): JSX.Element;
```

Renders `text` as Markdown with raw HTML escaped, only `http:`, `https:` and
`mailto:` links kept (opening in a new tab with `rel="noopener noreferrer"`),
images as links. Shows the plain text while the renderer loads.

## 5e sheet

| Test id                         | What                                                 |
|---------------------------------|------------------------------------------------------|
| `dnd5e-region-<id>`             | a region; in view mode only regions holding something |
| `dnd5e-empty-regions` **new**   | view mode: "Nothing recorded for: …"                 |
| `dnd5e-notes`                   | notes (Markdown in view)                             |
| `dnd5e-<persona key>`           | persona value (long ones Markdown in view)           |

## Roll for Shoes

`rfs-description`: Markdown in view, textarea in edit (unchanged id).

## Replacing a character (US6)

| Test id                        | What                                              |
|--------------------------------|---------------------------------------------------|
| `sheet-import-replace-dialog`  | the question (`role="alertdialog"`)               |
| `sheet-import-replace-confirm` | "Replace {old name}"                              |
| `sheet-import-replace-cancel`  | "Cancel" (focused on open)                        |
| `character-passage-out`        | the review's fade to black (`data-motion`)        |
| `character-passage-in`         | the character page's fade in (`data-motion`)      |

`data-motion` is `full` or `reduced`.
