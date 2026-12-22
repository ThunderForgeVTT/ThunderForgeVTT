# Rules that act

ThunderForge does some of a game's arithmetic for you. A condition changes
the rolls it should change, a spell calls for its saving throw, and damage
is adjusted by what a creature resists. It never decides for you. What it
works out arrives as an **offer** for the Game Master (or the token's
controller) to take or decline, and anything it cannot work out is left to
people, marked as such.

What a game's rules can do is declared by its game system. The D&D 5e system
that ships with ThunderForge is built from the System Reference Document
5.2.1. Another system may do less, and then less is automatic.

## Conditions

A condition on a token does what its system says it does, for as long as it
lasts:

- **Rolls**: an attack or a save it affects is rolled with Advantage or
  Disadvantage, or fails outright, and the roll says why.
- **Movement**: a condition that stops a creature moving, or slows it,
  shows in its movement allowance.
- **Other conditions**: one that brings others with it (Unconscious brings
  Incapacitated and Prone) shows them as well. Removing it removes them,
  unless something else put them there.
- **Damage**: a condition that gives resistance to all damage (Petrified)
  adjusts the damage offered.

Whatever the system leaves to people is listed as a reminder on the token's
conditions. A condition with a duration ends on its own when the turn order
reaches its end, and the log says so. A duration that started outside a turn
order is shown, and the Game Master ends it.

## Saving throws

**Calling for a save.** From an ability or spell with a save, choose
**Call for a save**, pick the targets on the board, and confirm. The
difficulty comes from the caster unless you give a fixed one. Each target's
save is rolled with its own modifiers and conditions, and the results come
back together.

**What follows a save** is offered, not applied: damage (full, half, or
none on a success), a condition on a failure, an effect that lasts. Each
offer shows what was rolled and why the amount is what it is.

**Players rolling their own.** In the world's settings, turn on **Players
roll their own characters' saves**. A player whose character is called on
then sees **Roll your save** in their dock; the Game Master sees whose saves
are still waiting. Monsters' saves are always rolled by the server.

When a save needs a choice only a person can make (a bonus the system
cannot see), the roll waits for that answer and says so.

## Resistances and immunities

Damage arrives in typed parts: an attack's slashing and its fire are
counted separately. Each part is adjusted by the target's traits, in the
order its system declares:

- **Immune**: none of it.
- **Resistant**: half, rounded down.
- **Vulnerable**: double.

The offer shows the rolled amount, the amount offered, and the reason for
each part, such as "resistant to slashing: 7 → 3". A condition the target is
immune to is never offered, and the save says so.

Creatures from the **Bestiary** come with their traits. A trait you add on a
sheet counts the same way.

## How much runs: statuses

Every spell, ability, item and condition has a status:

| Status             | What it means                                                                          |
| ------------------ | -------------------------------------------------------------------------------------- |
| **Runs**           | Everything its text says is done for you.                                              |
| **Runs partly**    | Some of it is done for you; the rest is listed, so you know what to handle yourself.   |
| **Needs a ruling** | Nothing in it is automatic; you decide what happens.                                   |

The status is shown wherever you use the entry: on its page, in the
compendium, on a save or an attack, and when you review a book you are
importing, before anything is kept.

**Marking "Needs a ruling".** If an entry runs in a way your table does not
want, a Game Master can mark it **Needs a ruling**, with a note. From then
on it is treated as needing a ruling in that world, and counted separately.
**Clear "Needs a ruling"** takes the mark away.

## The coverage page

**Rules coverage** (`/world/<your world>/rules`) counts, for a Game Master,
how many of the world's spells, monster abilities, items and conditions run,
run partly or need a ruling, and lists what would move the most entries.
Players do not see it.

## The SRD content

A Game Master can add any of the SRD 5.2.1's spells to a world from the
abilities compendium (**Add from your game system**), each with the rules its
text was read into. The bestiary offers all of its creatures, with their
armour class, hit points, challenge, speed and traits. Their actions stay text
on the sheet, for you to read.
