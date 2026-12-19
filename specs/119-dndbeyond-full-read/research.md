# Research: The Whole D&D Beyond Sheet, Read In (spec 119)

Each entry: Decision, Rationale, Alternatives considered. Measurements were
made on 2026-12-18 against the owner's own sheet, read locally into the
session scratchpad. The sheet, its text and its field dump are never
committed, quoted in tests or sent anywhere.

## R1. D&D Beyond's terms and the character data

**Sources read** (2026-12-18):

- D&D Beyond Terms & Conditions, `https://www.dndbeyond.com/terms-conditions`
  (last updated 2026-06-25). §5.2(I): "You may use D&D Beyond, Services, and
  the content solely for your personal enjoyment." §5.2(III): "Modifying,
  merging, distributing, reverse engineering, or creating derivative works
  from our services" is prohibited, and "We invite users to contact us for
  permission regarding these activities." §5.2(V): "The creation, use,
  distribution, or availability of cheats, exploits, automation software,
  bots, mods, hacks, spiders, spyware, scripts, trainers, extraction tools,
  or any other unauthorized software", and "any third-party programs that
  intercept or emulate communication between our services and our users".
  §5.2(VI): "refrain from accessing areas of the D&D Beyond website,
  Services, or servers that are not publicly available". §7.2: users own the
  content they share.
- `https://www.dndbeyond.com/robots.txt`: disallows `/api/`, `/members/`,
  `/cp/`, `/login`; does not mention `/characters/` or `/sheet-pdfs/`.
  `https://character-service.dndbeyond.com/robots.txt` answers 404.
- A third-party research write-up of the same endpoint,
  `https://github.com/askrzypczak/ttrpg-agents/issues/434`, quoting D&D
  Beyond staff: "We don't want to officially support this, due to the rapid
  changes that can happen at this stage", that the JSON "may change structure
  or how it works, with zero warning to you", and "we aren't making special
  exceptions for side projects to access our internal systems". Its own
  conclusion: do not build on it.
- D&D Beyond's forum thread "Removed (undocumented) API endpoints regarding
  character sheets" (`https://www.dndbeyond.com/forums/d-d-beyond-general/d-d-beyond-feedback/71065-removed-undocumented-api-endpoints-regarding?page=8`):
  the v3 character endpoint stopped working for importers in June 2020;
  no staff statement on the visible page.

**Finding**: the sheet PDF is a user-facing export: a person presses
"Export to PDF" and D&D Beyond publishes the file at a stable public address.
Spec 118 fetches that file, on the person's request, which is the reading of
the terms spec 118 R3 recorded. The character data is different in kind: it
is the internal service D&D Beyond's own pages call, undocumented, which
D&D Beyond staff have declined to support for third parties. Calling it from
ThunderForge is what §5.2(V) describes ("third-party programs that ...
emulate communication between our services and our users"), and knowing its
address and shape is the reverse engineering §5.2(III) names. The terms
invite asking for permission, and nobody has.

- **Owner decision (2026-12-18)**: PDF reader only. The character data
  source is out of scope unless D&D Beyond grants permission; what follows
  is kept as the record.
- **Decision (before the owner's answer)**: the character data source is **held**. Spec 119 builds the
  complete PDF reader and the assistant plan tool now. User Story 5 is fully
  specified and planned below so it can be built quickly if the owner says
  so, but no code for it lands until the owner answers Q1, with this finding
  in front of them. Recommendation to the owner: do not build it unless
  D&D Beyond grants permission (§5.2(III) invites the request); the PDF,
  completed, carries everything but uncut text, prepared spells and equipped
  items.
- **Rationale**: a stop condition in the brief ("if research finds the JSON
  source is against D&D Beyond's terms"). The finding is a plain reading,
  not legal advice.
- **Alternatives**: build it off by default and leave the decision to each
  operator (rejected for now: it ships the capability, and the project's own
  user guide says the import fetches "only the sheet PDF ... and nothing
  else"); ask D&D Beyond for permission (the owner's call; recorded as the
  recommended path).

## R2. The endpoint's shape, stability, and private characters

Measured once with `curl` and an honest `User-Agent: ThunderForgeVTT sheet
import`, no cookie:

| Request | Answer |
|---|---|
| `GET https://character-service.dndbeyond.com/character/v5/character/<owner's character id>` | `403`, `content-type: application/json`, `server: Kestrel`, `api-supported-versions: 5.0`, body `{"id":0,"success":false,"message":"An unexpected error has occurred","data":{"serverMessage":"Unauthorized Access Attempt.","errorCode":"…"},"pagination":null}` (165 bytes) |
| the same, character id `1` | `403`, `application/json` |

The owner's PDF is public (spec 118 R1 fetched it signed out), but the
character itself is not set to Public on D&D Beyond; the PDF bucket and the
character service apply different rules. From the sources in R1:

- **Shape**: an envelope `{ id, success, message, data, pagination }`; `data`
  is the character (name, base, bonus and override stats, `modifiers` by
  source, `classes` with subclass and class features, `race`, `feats`,
  `inventory` with `equipped`, `isAttuned` and container ids, `classSpells`
  with `prepared`, `notes` and traits in full, hit point fields, `campaign`
  with its members' usernames). About 550 KB, gzip.
- **Not in it**: derived values. Maximum hit points, armour class, save and
  skill totals are not stored; a reader must compute them from modifiers,
  which is a rules engine of its own and the main build cost.
- **Stability**: versioned in the path and in `api-supported-versions`;
  v3 was withdrawn for third parties in 2020; D&D Beyond's 2026 roadmap moves
  characters to a new engine during the year. Expect breakage without
  notice.
- **Who can read it signed out**: Public characters only. Campaign Only and
  Private answer 403 "Unauthorized Access Attempt".
- **Private characters**: the service does not take the `CobaltSession`
  cookie. A signed-in browser first exchanges it for a short-lived bearer
  token at a second host (`auth-service.dndbeyond.com`) and sends that token.
  Doing this server-side means sending the saved sign-in to a host ADR-125's
  spec 118 declaration does not list, and minting a derived credential the
  ADR does not describe.
- **Decision**: if built, the data source asks only for Public characters,
  signed out, at exactly one host and path shape; a saved sign-in is never
  sent to it (FR-072), and anything else falls back to the PDF (FR-073).
  The token exchange is not designed here: it needs an ADR-125 amendment and
  is the owner's Q2. For the owner's own character, which is not Public, the
  data source would never answer, so it would add nothing to the pilot.
- **Alternatives**: the exchange (Q2); a browser-side fetch by the person's
  own browser (refused by the service's cross-origin rules, per the R1
  write-up, and still the same terms question).

## R3. What the PDF prints, field by field

`pdfinfo` and a form-field dump (pypdf, locally) of the pilot: 6 pages,
1,378 widget fields. Findings that drive the design:

- **Prepared column (M9)**: all 63 `spellPrepared<n>` fields hold the text
  "O"; their appearance streams draw the letter "O" in Helvetica and nothing
  else, and the spell pages' content streams are the same template on both
  pages (no per-row marks). So the export records no preparation. Spec 048's
  invented fixtures mix "P" and "O".
  - **Decision**: a sheet with at least one "P" marks preparation, so "O" on
    it is "not prepared" (fixtures and older exports unchanged); a sheet with
    no "P" does not, so "O" is "not said". A spell whose prepared state is not
    said keeps the table's on a re-import (apply uses the existing value when
    the plan's is empty).
  - **Alternatives**: always "not said" (breaks exports that do mark "P");
    always "not prepared" (today: wrong for the pilot).
- **Equipment (M12, M14)**: `Eq Name/Qty/Weight<n>`, 21 rows filled.
  Weights of the rows add up to the printed WEIGHT CARRIED (68 lb.), and Oil
  prints 10 / 10 lb., so the WEIGHT column is the row total.
  - **Decision**: per-item weight = row weight / quantity (when the quantity
    is above 0), rounded to three decimals (20 bolts at 1.5 lb. are 0.075
    lb. each); rows of the same normalised name merge in the reader into one
    item with the summed quantity, the first row as its source and weight,
    and the item uncertain, naming both weights, when per-item weights
    differ. The planner's link merge adds quantities for items too, so any
    other reading gets the same rule.
- **Equipped (M16)**: no field, no glyph, anywhere. **Decision**: unread;
  the apply keeps an existing item's equipped state.
- **Features (M1 to M6)**: `FeaturesTraits1..6`, one text per column, `* Name •
  Source` heads, `| …` lines for uses and choices, `=== HEADING ===` sections.
  A sentence breaks across columns ("initiative" / "rolls."). Use lines take
  the forms `N / Rest • Activation`, `Name : N / Rest • Activation`,
  `Name: Activation`, and choices `Choice` or `Choice •`.
  - **Decision**: a `|` line is parsed as: optional `Label :` prefix (any
    spacing around the colon), then either a use (`N / Rest`) with optional
    `• activation`, or an activation alone when its first word after a count
    is one of Action, Bonus Action, Reaction, Special, Minute(s), Hour(s), No
    Action; anything else is a choice. A label equal to the feature's name is
    dropped; another label prefixes the activation ("Reactive Spell: 1
    Reaction"). A "<Class> Subclass" feature's choice sets that class's
    subclass. A "<n>: " name prefix is removed. A column that ends without a
    sentence-ending mark joins the next column's first line with a space.
- **Saving throw modifiers (M19)**: `SaveModifiers` holds one sentence per
  modifier. **Decision**: parse the three forms in FR-032 with the ability
  named by its abbreviation or full name, "all" for "saving throws" with no
  ability; the rest of the sentence after "saving throws" (minus a leading
  "that you make") is the condition.
- **Cut-off text (M20)**: `PersonalityTraits` ends "even in the" (the field's
  own value, not only its drawing). **Decision**: FR-040's boxes, flagged
  when the trimmed text does not end in `. ! ? … " ” ' ’ ) ]`. A false
  positive (a backstory written without a full stop) costs one confirmation.
- **Experience (M17)**: "(Milestone)" in `EXPERIENCE POINTS`. **Decision**:
  `identity.advancement = "milestone"`, and `identity.xp` unread, so the
  planner leaves experience points alone (today's read-but-empty value
  would plan a write of nothing).
- **Hit points (M18)**: `CurrentHP` empty, `TempHP` "--". **Decision**: the
  reader stays faithful (current unread); the 5e refine hook, on a first
  import with maximum hit points read, plans current = maximum as uncertain
  with the reason "Assumed full: the sheet leaves current hit points blank."

## R4. Where the new values live

- **Feature choice**: per character, not part of what the feature is (two
  clerics choose differently), so it belongs on the actor's link to the
  ability, like `prepared` and `uses_max`. **Decision**: `ContentLink.choice`
  in the neutral reading; a nullable `choice varchar(200)` on
  `world_actor_abilities`, written by apply, kept by rollback snapshots,
  exposed on the actor ability GraphQL type.
- **Ritual, concentration, split save/attack, worded casting time,
  per-item weight**: part of what the spell or item is, so `fields`
  (content hash). Consequence: content staged by reader version 1 and not yet
  adopted is staged again as "differs" on the next import; adopted content
  is unaffected (it resolves to the world's piece by name).
- **Advancement**: `trait_data.advancement`, enum `xp | milestone`, optional,
  in the 5e pack's schema; mapped from `identity.advancement`.
- **Saving throw modifiers**: `proficiencies.save_modifiers` in the reading
  (one leaf), mapped to `proficiency_data.saving_throw_modifiers` (array of
  `{ mode, ability, amount?, condition }`), ability names turned into the
  pack's own by the refine hook. The 5e sheet lists them under the saves.
  Rolling is unchanged: the owner decided they are informational.

## R5. The assistant's plan tool (M21)

- **Decision**: a query `dndBeyondImportPlan(jobId, corrections)` returning
  spec 048's `SheetImportPlan` (with its `planHash`), tagged
  `characters:write` like the other D&D Beyond job tools, built from the
  job's stored reading through the same preview path `sheetImportPreview`
  uses (so the fingerprint equals the app's). Refusals: not the caller's
  job, or not waiting for review ("NOT_READY"), exactly as
  `dndBeyondImportReview`. Reach: `("dndBeyondImportPlan", "jobId",
  IdKind::DndBeyondJob)` in `mcp/reach.rs`. Leak: the plan carries the
  actor's current values, which the caller can already see (they may import
  onto it: a Game Master, or the player who holds it); `player_leak_tests`
  gains the case. The merged schema's tool count goes from 167 to 168
  (`apps/thunderforge/src/mcp_mount.rs`).
- **Content details in the plan**: `SheetContentChange` gains `link` (a typed
  object: prepared, uses, recharge, quantity, attuned, equipped, choice) and
  `fields` (JSON), so both the review and the assistant can see quantities,
  uses and marks. The review shows them as one short line per row.
- **Alternatives**: tag `sheetImportPreview` itself (rejected: it takes a
  reading from the caller, which an assistant would have to copy whole from
  the review; spec 107 R8 keeps imports the person's decisions in the app).

## R6. Tests without the owner's PDF

- **Decision**: a new generated fixture, `wizard11-cleric1.pdf`, invented
  character and our own words, on the pilot's layout: two class sections with
  a subclass choice and a divine order choice, the four use-line forms, a
  level-prefixed feature, a sentence split across columns, a ritual spell, a
  concentration spell, a combined save/attack cell, every casting time code,
  "O" in every prepared cell, repeated item rows, a row of ten at a total
  weight, a double-spaced name, "(Milestone)", a blank current hit point
  box, a saving throw modifier sentence and a persona box ending
  mid-sentence. Its sha256 is pinned like the others. The pilot is checked
  locally with the existing `measure_corpus` example, never in CI.

## R7. The reader version

- **Decision**: `ddb-pdf` version "1" becomes "2". The browser (wasm) and
  the server link the same crate, so they move together; a plan reviewed
  against "1" is refused as a reader mismatch, which spec 048 already
  handles by reading again.

## R8. The pilot, read with version 2 (T082, 2026-12-18)

Run locally on the owner's pilot PDF; nothing from it is committed. Counts
only.

- **`measure_corpus`**: 1 sheet read, 0 refused. 238 fields read, 2
  uncertain (the personality traits and the backstory, both "may have cut
  this off"), 5 unread (the Cleric's subclass, which a level 1 Cleric does
  not have yet; experience points, the sheet says milestone; current hit
  points, blank; 2 hit dice "used" boxes, blank). 107 content rows, all
  read.
- **SC-001 holds**, gap by gap:
  - M1/M2: the Wizard's subclass is the choice under *Wizard Subclass*; 2
    features carry a choice (that one and *Divine Order*); 0 choices left in
    an activation.
  - M3: 4 features with uses; M5: 0 level prefixes left; M6: 0
    descriptions broken mid-sentence.
  - M7: 9 rituals, 0 "[R]" left in names; M8: 19 concentration spells;
    M9: 63 of 63 spells "not said" for prepared; M10: 14 saves and 4 attack
    bonuses split out, 0 cells still "a / b"; M11: 0 casting time codes
    left.
  - M12: oil 1 lb. each, and quantity × weight over every item comes to the
    68 lb. the sheet prints; M13: 0 double spaces; M14: Dagger quantity 2,
    0 item names on two rows; M16: equipped said on 0 items.
  - M17: advancement "milestone", experience unread; M18: current hit
    points unread and maximum read, so the 5e plan assumes full; M19: 1
    saving throw modifier (advantage, Constitution, with a condition); M20:
    the personality traits flagged.
- **SC-002 holds**: a field-by-field comparison of the version 1 and
  version 2 readings finds only these differences, each one this spec makes:
  - Fields: the subclass (M1), `identity.advancement` and
    `proficiencies.save_modifiers` (new), the reason on experience points
    (M17), the reasons on the two persona boxes (M20), the reader version.
  - Content: 110 rows become 107, the 3 item rows listed twice merging
    (M14); 9 spell keys change, every one the same name without "[R]" and
    now a ritual (M7); 1 feature key loses its "8: " prefix (M5) and is now
    the second Wizard *Ability Score Improvement*, which the planner merges
    by name.
  - Matched entries: 54 casting times in words (M11); 54 prepared values
    become "not said" (M9; the other 9 are the renamed rituals); 17
    concentration marks, 14 save abilities and DCs, 4 attack bonuses added
    (M8, M10); 2 choices, 1 use count and 1 recharge added, 2 activations
    removed and 1 changed (M2, M3); 3 feature or feat descriptions joined
    across columns (M6); 3 item quantities added, 1 weight per item, 1
    name's spaces collapsed (M12 to M14).
