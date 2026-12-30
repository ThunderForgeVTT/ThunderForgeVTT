# Contract: GraphQL and assistant tools

No new operation, scope or tool. All of it stays behind
`feature.picture_references`.

```graphql
enum DepictedAs { WOMAN MAN SOMETHING_ELSE }
```

| Operation | Addition |
|---|---|
| `generateImage(input)` | `depictedAs`, `depictedWords`: `ACTOR_SHEET` only; the answer is required there. `prompt` may be left out or empty for `ACTOR_SHEET` only |
| `requestActorSheetUpload(actorId, subject, …)` | `depictedAs` (required by the server), `depictedWords` |
| `updateActorReferenceSheet(actorId, subject, …)` | `depictedAs`, `depictedWords`; left out: unchanged |
| `ActorReferenceSheet` | `depictedAs` (null: not answered), `depictedWords`, `notice` |
| `ImageGenerationJob.notice`, `ImageUploadTicket.notice` | the disagreement notice, in the reply to the request only |

## Refusals

| Code | When |
|---|---|
| `DEPICTED_AS_REQUIRED` | a sheet is asked for, or an upload link, without an answer. Names the three choices and says to ask the person. Nothing is queued |
| `BAD_INPUT` | `depictedWords` without `SOMETHING_ELSE`, or over 60 characters; either field on another target |
| `PROMPT_REFUSED` | the person's own words contain a term the operator refuses |
| `PROMPT_INVALID` | an empty `prompt` for anything but a sheet, as today |

## Notice

> The short description says otherwise than the answer. The pictures follow
> the answer.

Someone who may not change the character gets the refusals they get today,
before any of the above.
