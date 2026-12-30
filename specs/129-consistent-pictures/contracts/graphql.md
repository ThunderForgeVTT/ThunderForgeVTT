# Contract: GraphQL and assistant tools

Every operation is also an assistant tool of the same name. All of it is
absent or refused while `feature.picture_references` or image generation is
off.

## Actions

| Operation | Scope | In the app |
|---|---|---|
| `actorReferenceSheet(actorId)` | `images:generate` | sheet panel |
| `placeViews(entryId)` | `images:generate` | views editor |
| `pictureReferenceLink(versionId)` (a mutation, as `imageCandidateLink`) | `images:generate` | seeing the picture |
| `updateActorReferenceSheet(actorId, subject)` | `images:generate` | correct the short description |
| `addPlaceView(entryId, name, words)` | `images:generate` | Add a view |
| `updatePlaceView(id, name, words)` | `images:generate` | rename, reword |
| `reorderPlaceViews(entryId, ids)` | `images:generate` | move up, move down |
| `generateImage` with a sheet or view target | `images:generate` | Draw |
| `generateImage` with `references` | `images:generate` | reference picker |
| `acceptGeneratedImage(id, confirmHidden)` | `images:generate` | Approve, Use |
| `discardGeneratedImage` | `images:generate` | Discard |
| `requestActorSheetUpload(actorId, subject)` | `characters:write` | Upload a sheet |
| `requestPlaceViewUpload(viewId)` | `lore:write` | Upload a view |
| `removeActorReferenceSheet(actorId)` | `content:delete` | Remove |
| `removePlaceView(id)` | `content:delete` | Remove |

A connection acting as one character reaches only that character's sheet,
and no views.

## `GenerateImageInput` additions

- `target.kind`: also `ACTOR_SHEET` (id is the actor), `PLACE_VIEW` (id is
  the view). A view's `prompt` becomes its words when approved.
- `subject`: required for `ACTOR_SHEET`, refused otherwise.
- `fromPortrait`: `ACTOR_SHEET` only.
- `references: [{ kind: SHEET | VIEW, id }]`: the id is the actor or the
  view. Refused for `ACTOR_SHEET` and `PLACE_VIEW` (FR-014). Omitted means
  none; the server never adds one.

The availability answer lists, for a target, the `suggestedReferences`
(FR-011). The dialog preselects them; an assistant is told to pass them.

## Job and record additions

- `references: [{ position, kind, version, removed, name, id }]`; all but
  `position` are null (`removed` is false) unless the reader may change that
  character or place, so anyone else learns only that one was used (FR-030).
- `hiddenReferences: Boolean`: see `HIDDEN_REFERENCES`.
- Availability, worker keys and shares: `references: SUPPORTED | UNSUPPORTED
  | UNKNOWN`, and `referencesNotice` when a shared machine would receive
  them (FR-025).
- A sharer's awaiting request: `referenceCount`, nothing else.
- `moderationCasePictures(caseId)`, for administrators only and not an
  assistant tool: the pictures painted from a reported reference (FR-032).

## Refusals

| Code | When |
|---|---|
| `REFERENCE_NOT_AVAILABLE` | hidden from the asker, not theirs to change, absent, in another world than the picture, without an approved picture, taken down or no longer a location. One fixed sentence for all of them (FR-021) |
| `TOO_MANY_REFERENCES` | a fourth character, a second view, or the same one twice |
| `GENERATOR_WITHOUT_REFERENCES` | no connected generator can use them; offers to ask without |
| `HIDDEN_REFERENCES` | accepting without `confirmHidden` (research R11) |
| `TOO_MANY_VIEWS` | a 13th view |
| `NOT_A_PLACE` | views on an entry that is not a location, for someone who may edit it |

For someone who may change the character, the app knows from
`actorReferenceSheet` that a sheet is missing and offers to draw one; the
refusal itself does not say (US3 scenario 3).

## Pictures

`GET /api/picture-references/{versionId}`: session, current rights checked
each time, `private, no-store`. Everyone else gets the 404 an unknown id
gets.
