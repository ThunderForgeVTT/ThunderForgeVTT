# Research: One Rule, Each Character's Own Numbers (spec 122)

Each entry: Decision, Rationale, Alternatives considered. The four sheets
were read locally (pypdf in the session scratchpad, 2026-12-19). Their text
is never committed, quoted in tests or sent anywhere; the findings below
name field names and shapes only, and quote the few phrases the brief
itself quoted.

## R1. Where "saving throws" goes (D1)

**Measured**: the `SaveModifiers` widget on two Barbarian sheets. Its `/V`
is "Advantage on DEX  unless you are Incapacitated." and its appearance
stream draws the runs `(Advantage )`, `(on )`, `(DEX )`, `( )`, `(unless )`…:
the words are in neither. No other annotation or page text overlaps the
box. The same character's Danger Sense feature text says "Advantage on Dex.
saving throws unless…". On the pilot (spec 119) the box reads "Advantage on
CON saving throws that you make to maintain Concentration.": D&D Beyond
writes "*Mode* on *ABILITY* *restriction*", and only that restriction
names saving throws.

- **Decision**: the reader is not dropping anything; the export never had the
  words. The reader reads the elided form as a modifier (ability, condition
  after it) and writes the note with "saving throws" in the gap and single
  spaces. "Advantage against being poisoned" (Warforged) is a modifier on
  all saves with that condition.
- **Rationale**: the brief asks that the line read as the sheet means it;
  the structured modifier is what the 5e sheet shows under the saves.
- **Alternatives**: leave the note as printed (keeps the export's gap, which
  is the reported defect); drop the note when the box is read (changes spec
  119's tested behaviour that the note stays).

## R2. Whose numbers an attack rolls (D2)

**Measured**: the 5e refine hook (`attacks`) puts an attack row's to-hit and
damage on the piece it rides on (an item or a spell of that name) or on the
row itself staged as a feature, as `fields.attack` (spec 046's `ATTACK_ROLL`
and `DAMAGE` effects). Adoption writes them as the world entry's effects
(`staged_content/attack.rs`). A piece resolves to the world's entry by kind
and name alone (`WorldIndex::lookup`), so every later character links the
first character's numbers. The attack flow (`combat::weapon::parts_of_pg`)
reads the world entry's effects; it knows the attacker's actor but does not
use it for the formulas. The play dock (`characterRolls.ts`) shows the world
entry's effects. Spells: the reader puts the printed save DC and attack
bonus in the spell's `fields` (spec 119 FR-013).

- **Decision**: **per-link numbers**. The character's printed attack (to-hit,
  damage, save DC, as spec 046 effects) is kept on its link to the piece
  (`world_actor_abilities.attack`, `world_actor_inventory.attack`). The
  attack flow and the play dock use the link's effects for `ATTACK_ROLL` and
  `DAMAGE` when present, otherwise the world entry's. What a piece is
  compared by (its identity, R4) leaves the numbers out, so two characters'
  Unarmed Strikes, Fire Bolts or Longswords are one piece.
- **Rationale**: the numbers are base data *of the character's sheet*: D&D
  Beyond has folded in what ThunderForge does not model (magic weapon
  bonuses, fighting styles, Martial Arts dice, feats such as Tavern Brawler
  or Grappler, multiclass casting abilities). The printed number is the only
  correct one we have. AGENTS.md's base-versus-derived rule is honoured in
  its intent: the world entry holds the rule, each character holds its own
  values, nothing is computed twice in two places.
- **Alternatives considered**:
  - *Derive from the character's stats* (Unarmed Strike = STR mod +
    proficiency; spells from `spell_data.spell_attack_bonus`): right for a
    plain fighter, wrong for a Monk (DEX, Martial Arts die), a Tavern
    Brawler, a magic weapon, an Archery fighting style; needs the attack flow
    to bind actor values into formulas (no such binding exists: placeholders
    are caller-supplied), and offline replay parity with it. Kept as a later
    option for content a GM attaches by hand; spells could use it first.
  - *Match a world entry only when numbers agree, else stage a variant*:
    one world entry per number set: five Unarmed Strikes for the GM to
    adopt, which D2d's report says is the problem.
  - *Formula placeholders on the world entry* ("1d20 + @str + @prof"): the
    same rules gap as deriving, plus every roller must bind them.

## R3. Feature text with the character's numbers (D2d)

**Measured** (four sheets): D&D Beyond prints computed values into feature
text ("base AC equals 16/17", "becomes 24", "12 Temp. HP", "3 kinds" /
"4 kinds", "increases by 24", "DC 17"). The planner hashes a piece's
`fields` (description included) to decide StagedExisting versus DIFFERS.

- **Decision**: (a) a feature's, feat's or species trait's description is
  compared with every digit run replaced by `#`; (b) when the printed
  description has a digit, the character's printed text is kept on its link
  (`world_actor_abilities.details`) and shown on its sheet in place of the
  world entry's text; (c) the world entry keeps the first importer's text,
  as today.
- **Rationale**: one rule is one piece for the GM to adopt; each player
  reads their own number.
- **Alternatives**: rewrite numbers in the world text to a placeholder (ugly,
  and invents text the sheet did not print); match on name and source and
  ignore the description entirely (loses the homebrew-variant check spec 048
  built DIFFERS for); keep the text only on the link and none on the world
  entry (the GM adopts an empty rule).
- **Scope of (a)**: spells and items keep their numbers in their identity:
  their numbers are the rule (1d10 is Fire Bolt; 3 lb. is a Longsword).

## R4. How the pack says what a piece is compared by

The planner hashes `fields` before the refine hook and again after it, when
the hook changed them. The pack's knowledge (which numbers are the
character's) belongs in the pack.

- **Decision**: `ContentChange.identity: Option<Value>`, set by the refine
  hook, hashed instead of `fields` when present. Absent (skipped in JSON) for
  everything else, so other packs' plans and hashes are unchanged. The
  planner re-resolves a change when its hash *or its normalised name*
  changed.
- **Alternatives**: digit masking in the neutral `content_hash` (puts 5e
  knowledge in the neutral crate and would merge homebrew spell variants);
  moving the numbers out of `fields` (the world entry would have nothing to
  roll for a GM-attached NPC, A3).

## R5. Existing actors (Birdie, Sir Grabs, zed, Kolgrim)

- **Decision**: a re-import corrects them. Apply already rewrites every link
  a re-import keeps (`write_ability_link`/`write_item_link` update by piece,
  spec 119 T092), so it now writes `attack` and `details` as well. Nothing is
  corrected without a re-import.
- **Consequences, recorded**: content staged under the old comparison and not
  yet adopted is staged once more as differing on the next import (the same
  one-time cost spec 119 R4 accepted); the GM rejects the older piece. A
  re-import of a character whose numbers were the world entry's own (Birdie)
  changes nothing it rolls.
- **Alternatives**: a backfill from stored readings (needs the reader output
  re-planned against today's world, outside an import's review, and could
  undo a GM's adoption choices; rejected).

### R5a. Variants already adopted as separate world entries

The owner's world had every staged piece adopted before this landed, so the
per-character variants are now world entries that share a name (two
*Unarmored Defense*, two *Weapon Mastery* features).

- **Decision**: they are folded on re-import. A world entry is found by
  vocabulary and name, oldest first (`WorldIndex::load`), whatever its text.
  A re-import resolves the rule to the oldest entry. `existing_link` finds
  the character's current link by name and moves it there, with the
  character's own text and numbers on the link. Once every character
  holding the newer duplicate has been imported again, no character holds
  it, and the Game Master deletes it as any other world entry. Nothing is
  staged and nothing is deleted automatically.
  `a_reimport_folds_a_character_onto_the_older_of_two_world_entries` is the
  guard.
- **Not folded, recorded**:
  - Two rules that really share a name (Tough as 2014 and as 2024 text)
    also resolve to the oldest entry. This predates spec 122, which matches
    the world by name. The character's own printed text rides on its link
    (Tough prints a number), so its sheet shows its own rule.
  - Generic species traits: a re-import now names them for the species
    (*Dwarf Speed*). That stages one new piece per species for the GM, and
    the generic world entries stop being linked.
- **Alternatives**: a GM merge action (repoint links from one world entry to
  another, then delete it). It is more general, but it is a new mutation
  with its own permission rules and review; left as a follow-up. A one-off
  SQL fold run on the owner's world was rejected: re-import does the same
  thing inside the import's own review and rollback.

## R6. Defences box, kind first (D3)

**Measured**: "Resistances - Poison \nImmunities - Disease, Magical Sleep"
(Warforged) and "Immunities - Critical Hits" (Barbarian/Goliath); the
fixture form is "Poison - Resistance, Disease - Immunity". The reader splits
on newlines *and* commas and understands only "*type* - *kind*".

- **Decision**: per line: if the left of " - " is a kind word (resistance(s),
  immunity/immunities, vulnerability/vulnerabilities), the right is a comma
  list of types; otherwise the old per-comma "*type* - *kind*" form. A type
  that is neither a damage type nor a condition stays in the note, under its
  kind ("Immunities - Disease, Magical Sleep").

## R7. Species traits with generic names (D4)

- **Decision**: the reader names a species trait whose name is one of Age,
  Alignment, Size, Speed, Languages, Creature Type, Ability Score
  Increase(s) "<Species> <Trait>" ("Goliath Speed"). Done in the reader, where
  the section heading names the species.
- **Rationale**: these traits say different things per species; matching by
  name linked one species' text to another's.
- **Consequence**: a re-import stages the qualified trait once as new; the
  old shared world entry stays for the GM to remove.
- **Alternatives**: qualify in matching only (the world's entry name is what
  the index matches by; the name would have to change anyway); keep the
  character's text on the link for every species trait (fixes what a player
  reads, but leaves Goblin and Warforged "Speed" as DIFFERS variants).

## R8. Rage (D5)

**Measured** (two Barbarian sheets): "* Rage • PHB-2024 51" with no text and
no `|` line; ACTIONS lists other limited uses ("• 1 / Long Rest") but not
Rage; no resource box prints it.

- **Decision**: the 5e refine hook plans Rage's uses from the Barbarian level
  when the sheet prints none: 2 (levels 1-2), 3 (3-5), 4 (6-11), 5 (12-16),
  6 (17-20), recharge `long_rest`, the change uncertain with the reason
  "The sheet prints no uses for Rage; N is the Barbarian table's number at
  level L." Text is not invented.

## R9. Choices (D6)

**Measured**: the Weapon Mastery feat prints `| Halberd (Cleave) •`, the
mastery's text, `| Light Hammer (Nick) •`, its text, then `| Cleave
(Halberd): 1 Action`, `| Nick (Light Hammer): 1 Action`; "4: Weapon Mastery"
and "10: Weapon Mastery" (feat section) add one choice each. Giant Ancestry
prints a choice, its text, and a nested `| 4 / Long Rest • 1 Bonus Action`.

- **Decision**: every choice line is kept, joined with "; " (the planner's
  merge joins choices of merged rows the same way). Text and activations
  after a feature's first choice line are the character's: they go to the
  link's `details`, not to the feature's description or activation. Uses
  under a choice stay the link's uses.
- **Result**: Weapon Mastery (feat) is one piece with no description of its
  own; each character's link holds "Halberd (Cleave); Light Hammer (Nick)"
  and the masteries' texts. The class feature *Weapon Mastery* (kind
  feature) and the feat stay two pieces.

## R10. Reader version and the fixture

- **Decision**: `ddb-pdf` "2" becomes "3" (spec 119 R7: a plan reviewed
  against "2" is read again). A new generated fixture pair,
  `barbarian12.pdf` and `barbarian12-twin.pdf`, invented, our own words, on
  the measured shapes: the elided and "against" save modifiers (with
  conditions of our own), a kind-first defences box, Unarmed Strike and a
  Longsword at different numbers, Unarmored Defense and a relentless
  feature with printed numbers, Rage with no use line, a Weapon Mastery feat
  with two choices and their texts, and generic species traits under two
  different species.
