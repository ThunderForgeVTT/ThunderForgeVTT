# Screen Contract

Design: "Party first", chosen by the owner on 2026-12-31.

## The page: `/world/:id/actors`

- Heading **Actors**. To Game Masters: "Everyone in this world: the players'
  characters and the people and creatures they meet." To players: "Your
  party, and the people you've met."
- Actions for Game Masters: Bestiary (its drawings suit any game system), Quick NPC,
  New actor (character or NPC).
- **Quick choices** with counts: Everyone, Unassigned characters (Game
  Masters), Player characters, NPCs.
- **Search**, **Sort**, **View** (grid or table), **Portraits** (show or
  hide), and in part 2 **Select**.
- **Filters**: one button per filter the world has data for. Each opens a
  list of values with counts. On a phone all filters are behind one button
  that opens a sheet. Active filters show as removable chips.
- A live count: "12 of 40 actors".

## Sections

1. **Player characters**, unassigned first. Large card: portrait, name, "Player
   character", player's name or "Unassigned" (dashed border as well), class
   and level, "Players can pick this" where offered, and for Game Masters
   "Give to a player".
2. **NPCs**. Compact row: small portrait, name, "NPC", type, and for Game
   Masters "Hidden from players" or "Players can see this". Group by type or
   nothing; part 2 adds home town and faction.

A section with nothing in it is left out. Any sort but the default orders
within the sections; unassigned characters lead only in the default order.

The **table** has the same sections and facts as columns: name, player, class,
level, type, visibility, changed, actions. On a phone it scrolls inside its
own frame.

**Hidden portraits**: no picture and no gap where it was, in both views.

## Card actions

The name is the link to the actor. The rest is in one menu, holding only what
the viewer may do: Preview, Edit, Change portrait, Build look, Give to a
player, Let players pick it / Stop, Show to / Hide from players, Turn into an
NPC / a player character. Free from player is on the Players page and linked.

For an assigned character "Turn into an NPC" stays in the menu but says why
it can't be used: "Played by Mira. Free it first."

## Dialogs

- **Turn Bram into an NPC?** Players will no longer see Bram, and can't pick
  it. Anyone you gave access to by hand, and anyone whose token it is, still
  can. Its sheet, inventory, pictures and tokens stay. Button: "Turn into an
  NPC".
- **Turn Osk into a player character?** Every player in this world will see
  Osk and its sheet as far as sheets are shared, and any player without a
  character can pick it right away. Button: "Turn into a player character".
- **Give Bram to a player**: the players; those with a character are shown,
  disabled, with "Plays Tova".

A refusal is shown in the dialog, which stays open.

## States

Loading: skeleton cards. Failure: the message and "Try again". Empty world:
what to do first. No match: "No actor matches. Try another word, or take a
filter away." and "Clear search and filters".

## The party

Each character in the overview's "The party" links to its page.

## Part 2

- Home town and faction on cards, in the table, in filters, sort and groups.
- Filters include "No home town" and "No faction".
- On the actor's page: two fields. Typing offers readable Locations or
  Factions; any other text is kept as text, and the field says that anyone who
  sees the actor sees it. For players only on the character
  they hold.
- **Select**: tick actors, then "Set home town" or "Set faction" for all.
- Location and Faction pages: "Who lives here" and "Members".

## Accessibility

WCAG 2.2 AA. Tags are words, never colour alone. The count is announced.
Quick choices and view buttons are pressed buttons. Dialogs and sheets return
focus to what opened them.
