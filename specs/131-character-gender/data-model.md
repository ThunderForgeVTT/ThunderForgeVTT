# Data Model: Generated Characters Keep Their Gender

Migration `202612301000010000_depicted_as`.

## Columns

On `actor_reference_sheets`, `image_generation_jobs` and
`image_upload_tickets`, beside `subject`:

| Column | Type | Rule |
|---|---|---|
| `depicted_as` | TEXT, null | `woman`, `man` or `something_else`; null: not answered |
| `depicted_words` | TEXT, null | 1 to 60 characters, only with `something_else` |

On jobs and tickets both are null unless the target is `actor_sheet`. An
`actor_sheet` row may have none: it was made before this migration.

`image_generation_jobs.prompt`: 1 to 2 000 characters, or empty when the
target is `actor_sheet`.

`picture_reference_versions` is unchanged. A sheet drawn without words has
null `words`, as an uploaded one does.

## Life of an answer

- **Asked**: stored on the job or ticket.
- **Approved or uploaded**: written to the sheet with the description. A job
  or ticket without one leaves the sheet's answer as it is.
- **Changed**: on the sheet only; no version, no change to made pictures.
- **Read by the generator**: from the sheet when a picture is asked for, and
  kept in the job's `painted_prompt`.
- **Copied, exported, deleted**: with the sheet's description. Removing a
  sheet's picture keeps both, as it keeps the description today.

## Down

Drops the columns. Fails if a sheet was asked for with no words, unless
those jobs are removed; the down migration writes "-" for them.
