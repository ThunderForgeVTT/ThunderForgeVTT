# Research: Generated Characters Keep Their Gender

## R1. The wording, proven before building

**Decision**: the answer leads the description: `woman, a tall big haired
red head`. The library then writes "The woman, a tall big haired red head
from image 1 …" and "Character reference sheet of one woman, a tall big
haired red head: …".

**Evidence** (2026-12-30, FLUX.2 [klein] 4B, seeds 11, 22 and 33, RTX 3090
Ti, none of the descriptions naming a gender):

| Picture | Answer | Showed it |
|---|---|---|
| token on an armoured horse, from the owner's sheet | woman | 3 of 3 |
| at a forge, from the same sheet | woman | 3 of 3 |
| new sheet, Clothes and pose empty | woman | 3 of 3 |
| new sheet, "a tall innkeeper with a long braid", empty | man | 3 of 3 |

All six sheets show the character alone, with no scene. Without the answer
the same token was a man in at least 2 of 3, and a new sheet in 3 of 3
(spec, Overview). SC-001 is the real test.

**Alternatives considered**: a closing sentence ("the same face, sex and
build as image 1") gave no clear gain. A strength setting does not exist.
Changing `mbr-storyboard` is not needed: it takes the description whole.

## R2. When the description already says it

**Decision**: a short list of plain words per answer, matched as whole
words, in `config/depicted-words.json`, read by server and web. A word for
the answer in the description: nothing is added. Only words for the other
answer: the notice. Possessives ("the king's man's coat") are not matched.

**Rationale**: words that name somebody else ("missing his wife", "sworn to
the queen") are left out of the list, because a false "already says it"
would bring the fault back, while saying it twice costs nothing. "Girl" and
"boy" count, so that a child is not called a woman or a man. One file keeps
the web's notice before drawing and the server's reply the same, as
`feedback-redaction.json` does.

**Alternatives considered**: asking a model (cost, and a guess); suffixes
such as `-man` ("human", "shaman"); a server query per keystroke.

The list is English, as is the sentence around it.

## R3. Something else

**Decision**: the person's own words lead in the same way ("brass
automaton, tall, with copper eyes"), unless the description contains them.
With none, nothing is added. There is never a disagreement notice for it.

## R4. Where the answer is kept

**Decision**: nullable columns beside `subject` on the sheet, the job and
the upload ticket. Not on versions: like the description it is current, not
history. Null means not answered.

**Rationale**: jobs and tickets carry it so that what is stored on approval
is what was drawn. One waiting from before the migration carries null, which
leaves the sheet's own answer alone.

## R5. An answer that is missing or left out

**Decision**: the GraphQL field is optional so that the server answers with
its own fixed refusal, `DEPICTED_AS_REQUIRED`, instead of a schema error an
assistant cannot pass on. On `updateActorReferenceSheet`, leaving it out
leaves the answer as it is.

## R6. The notice for an assistant

**Decision**: the reply of the request itself carries it: `notice` on the
job from `generateImage`, on the upload ticket, and on the sheet. It is not
stored, and not on the job when read again, so it reaches only the person
who asked.
