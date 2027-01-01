# A world's pages

Every world has a set of pages: its home, the lore, actors, items,
abilities, books, objectives, and a page for each character, item and entry. They all
sit inside the same frame, so you can move between them without losing your
place.

## Getting around

The world's name and icon sit at the top of every page, with **Play** beside
them. The navigation lists the world's areas: a column on a computer, a
strip of chips under the header on a phone.

The world's home is one long page with a section for each area. Scrolling
moves the navigation along with you, and a click in the navigation scrolls
there. Areas with a page of their own (lore, actors, items, abilities,
books, objectives) show a short preview on the home, with **All … →** leading to
the full page.

Your browser's back button works throughout: going back to the home puts you
where you were on it.

## Actors: everyone in one place

**Actors** holds the players' characters and the NPCs together. Every card
says which of the two it is, and a character's card says who plays it, or
**Unassigned**. The name opens the actor.

- **Find someone.** Search by name, home town or faction, or press **Unassigned characters**,
  **Player characters** or **NPCs**. The filters below narrow further: by
  player, by whether players can see an NPC, by home town and faction, and by
  what your game system   writes on its sheets, such as level, class or creature type. A filter your
  system has nothing for isn't there.
- **Sort** by name, by what changed last, by home town, or by level.
- **Share what you see.** The search, filters and sort are in the page's
  address, so a bookmark or a link brings them back. A player who opens a
  Game Master's link still sees only what players may see.
- **Pictures or a table.** The two view buttons switch between cards and a
  table, and **Hide portraits** leaves the pictures out. This browser
  remembers both.

The menu on each card holds what you may do with that actor: preview it, edit
it, change its portrait and, for a Game Master, give it to a player, show or
hide it, or turn it from a character into an NPC and back. See
[Characters for your players](./characters-for-your-players.md#from-character-to-npc-and-back).

## Home towns and factions

Every character and NPC can have a home town and a faction. Type one, or
choose an entry from your lore: places are offered for a home town, factions
for a faction. A lore entry stays linked, so renaming it renames it here too.

- **One actor**: open it for editing; both fields are under its description.
- **Several at once**: in **Actors**, press **Select**, tick the actors, then
  **Set home town** or **Set faction**.
- **Your own character**: a player can set both on the character they play,
  and on no other.

A place's lore page lists **Who lives here**, and a faction's its
**Members**. Players see a home town or faction only if they may read its
lore entry, and those lists leave out every NPC hidden from them. One typed
as plain text shows to anyone who can see the actor.

## Two homes

A Game Master's home is for running the game: the overview, scenes, who is
playing, actors, lore and its drafts, objectives, what players brought in, and
the world's settings.

A player's home starts with their own character: their card and sheet, and
what happened last time. Then comes what is theirs to see: the party, the
people they've met, what the table knows, what the table is after, and what
they carry. The rest of the world follows: the table's overview, the scenes
they can see, items, books and abilities.

## Lore

**Lore** has a page of its own. Search finds entries by title and by text.
The tree shows the entries as the Game Master filed them, tags narrow the
list, and the newest changes are listed first. A world map, if the Game
Master added one, leads the page and opens full size.

An entry's address is its own id, never its title, so renaming an entry never
breaks a link to it. Old title-based addresses still work and send you to
the entry.

## Hiding and showing

A Game Master can keep any lore entry, and any NPC, to themselves.

- A new lore entry can start **Hidden from players**: a draft. Drafts are
  listed on your home so you don't lose track of them.
- When the moment comes, open the entry or the NPC and choose **Show the
  party**, or **Show only…** to pick the characters who learn it.
- **Shown to** lists who knows. Withdraw a showing from there; the players
  stop seeing it at once.

A player never receives anything hidden from them. Hidden entries don't
appear in their lists, their searches, their counts or their links.

## See a player's view

To check what a player sees, a Game Master uses **See a player's view** on
their home and picks the player. A banner reads "Seeing _name_'s view,
changes are off" while it lasts. Every page then shows exactly what that
player sees, and nothing can be changed. **Back to my view** ends it. The
board isn't covered: playing still shows your own view.

## Links between pages

Write `[[` in lore, in a description, or in an objective, and pick a name:
a lore entry, a character, an item, an ability, a scene or an objective. It
becomes a link. A link stays inside the world's frame when clicked.

Every page lists **Linked from**: the pages whose text links to it. An item
also shows **Carried by**, the characters you may see who hold it.

A link only works for a reader who may see its target. To anyone else it
reads as plain words, so a link never gives away what is hidden. Links are
decided by who wrote them, too: a player's link to something only the Game
Master can see stays words, even for the Game Master.

## Linking as you write

When you save a lore entry, ThunderForge links the first mention of every
other entry's title or alias in it, once per entry named. It never links a
name inside code or an existing link, a name shorter than three letters, a
name two entries share, or an entry hidden from players. After a save, the
status line says how many names it linked.

While editing, **Linked for you** lists the links made for you. **Undo**
turns one back into plain words, and it stays words: that entry is never
linked there again for you.

A Game Master turns this off, or back on, for the whole world from the lore
page with **Link names as you write**. It is on for a new world.

## Link the whole world

For lore written before linking as you write, a Game Master presses **Find
links** under **Link the whole world** on the lore page. It lists, entry by
entry, each unlinked mention with its sentence. Accept them all, accept or
reject an entry's, or pick one at a time with **Link** and **Don't link**. A
rejected one is not offered again. If someone changed an entry since you
looked, it is left alone and you are told to look again.

## Relationships

An entry's page lists its **Relationships**: "member of The Humming Order",
"parent of Wren". **Add a relationship** picks how this entry relates and to
which entry; a note is optional. Each relationship reads correctly from both
ends: Wren's page says "child of Mother Hesk". Anyone who may edit either
entry adds one; a player sees one only when they may see both entries, and a
Game Master's **Keep it to myself** keeps it from players altogether.

Eight kinds come with every world: member of, ally of, enemy of, located in,
parent of, rules, worships and serves. Under **Your kinds of relationship**
on the lore page, a Game Master adds the world's own, with how each reads
from the first entry and from the second, or **Reads the same both ways**.
A kind can be renamed, retired (its relationships stay, new ones can't use
it), have its relationships moved to another kind, or be deleted once
nothing uses it.

## The relationships graph

**Relationships graph** on the lore page draws the entries and how they
relate. Filter by kind of entry and kind of relationship, zoom and pan, and
open an entry from its node. The list beside it says the same in words.

## The world's look

A Game Master gives a world its look under **System settings**, in **The
world's look**:

- **Icon**: beside the world's name, and on a shared link. Square works
  best.
- **Header**: a banner behind the world's name at the top of every page.
- **Background**: behind the world's pages, softened so text stays
  readable.
- **World map**: leads the lore page, and opens full size to zoom and pan.

## Link previews

**Show link previews** is off for a new world. Off, a link to the world
pasted into a chat shows only ThunderForge's own card, and says nothing
about the world.

On, the preview shows the world's name, the start of its description, and
its header or icon. Anyone holding the link can see those three things.
Nothing else is shared, and search engines are always told to keep the
world out of their results.
