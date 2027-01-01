# AI assistants

You can connect an AI assistant, such as Claude, to ThunderForge, and ask it
to help with the writing around a game: fleshing out lore, drafting an NPC,
filling in a character's backstory, tidying an objective's wording, or
reading a sourcebook you own.

An assistant helps a person. It never runs the game: it cannot roll, take a
turn, move a token, run combat, or decide what happens at the table. The
people at the table do that.

What an assistant writes arrives in the world like anything else you write,
and is marked as written with an assistant's help, so everyone at the table
can tell.

## Never an AI Game Master

ThunderForge is for people playing together, and a person runs every game.
An assistant can help a Game Master prepare, or a player flesh out their
character, but nothing here lets one run the table: there is no permission
for turns, rolls, tokens, combat, scenes in play, objective progress or
rewards, and none will be added. An assistant also never deletes anything.

## Where what it reads goes

What an assistant reads here (lore, characters, a book's entries) is sent
to the assistant you connected, and so to whichever AI provider runs it,
under that provider's terms. Connect only an assistant you would show those
pages to, and choose the worlds and the perspective with that in mind.

## Before you start

An instance's operator decides whether assistants may connect at all. If
the steps below end with "assistants are switched off on this instance",
ask whoever runs it. (Running your own instance: it is the `feature.ai_assistants` setting
under **Features** in the admin settings, or
`THUNDERFORGE_FEATURE_AI_ASSISTANTS=true`. It starts off. Each connection
may make 60 calls a minute, in bursts of up to 20; in this version those
limits are fixed. The admin settings' Storage section shows what assistants
wrote for each account, month by month.)

Each world's Game Masters decide what assistants may do in that world; see
[What a world allows](#what-a-world-allows).

## Connecting one

Your instance's assistant address is its own address with `/mcp` on the
end, for example `https://vtt.example.com/mcp`. Give that to your assistant;
it does the rest, and sends you to ThunderForge to agree.

- **Claude Code**: run
  `claude mcp add --transport http thunderforge https://vtt.example.com/mcp`,
  then start Claude Code and type `/mcp`, pick **thunderforge** and
  authenticate.
- **Claude Desktop** and **claude.ai**: add a custom connector with that
  address in the connector settings, then connect it.
- **The MCP Inspector** (for trying it out): run
  `npx @modelcontextprotocol/inspector`, choose the streamable HTTP
  transport, enter the address and connect.

Any assistant that speaks MCP over HTTP with OAuth sign-in works the same
way.

### The consent page

Your browser opens ThunderForge's page **Connect &lt;assistant&gt;**. Sign in
first if you are not. It shows which assistant is asking and where it will
send you back to. Check that is what you expect.

**Which worlds, and as whom.** Each of your worlds that allows assistants is
listed. For each, choose:

- **Not this world**: the assistant cannot see it at all.
- **As Game Master** (worlds you run): it reads what you see as the Game
  Master, and writes as you may.
- **As &lt;a character&gt;**: it reads what that character's player sees.
  For a player, that is a character you have claimed. For a Game Master, it
  is a player character you made and play yourself.

**What it may do.** Tick what the assistant may do. Reading is ticked; the
rest are off until you tick them. Each says what it allows:

- read the worlds you chose, as you see them;
- write and edit lore entries;
- write and edit characters and NPCs you may edit, and, for a Game Master,
  turn a character nobody plays into an NPC or an NPC into a character;
- set an actor's home town and faction, where you could do so yourself;
- write and edit items and abilities;
- write and edit objectives, their sub-tasks and planned rewards (never
  progress, and never granting a reward);
- write into your collections, and give you a link to import a book;
- set your worlds' own images, and add art and backgrounds to scenes (never
  a scene in play);
- delete lore, items, abilities, objectives, inventory entries and images
  you may delete.

An assistant never gets more than you can do yourself, and deletes nothing
unless you tick the last line. Where a world does not allow writing for the way you connected,
the page says so beside it.

Press **Allow** and you go back to your assistant, which is now connected.
**Decline** sends it away with nothing.

## What it can and cannot see

An assistant reads exactly what the person and perspective it connected as
would see in the app, and no more:

- connected as a player's character, it sees what that player sees: hidden
  lore, NPCs that have not been shown, objectives and steps the Game Master
  has not shown, and rewards the party has not been told of all stay
  hidden. When the Game Master shows something, the assistant sees it too;
  when it is hidden again, the assistant loses it;
- connected as a Game Master's own character, it reads as that character's
  player would, not as the Game Master;
- connected as Game Master, it sees what you see.

It reaches only the worlds you chose. Asking about any other world is
refused, even one you belong to. An assistant finds those worlds by asking
for them (its `assistantWorlds` tool), so you can say "the Apprentices"
rather than look up an id.

## What it can and cannot do

With the scopes you allowed, an assistant writes the way you would in the
app: lore entries (including moving one under another, or restoring an
earlier revision), characters and NPCs and what they know and carry, items
and abilities with their effects, attacks and prices, and objectives with
their steps and planned rewards, in the order you want.

### Working through your lore

An assistant finds its way around a world's lore without loading every
entry at once:

- **Search** (`searchLoreEntries`) finds entries by words in their title or
  text, newest first, a page at a time, each hit with a short excerpt.
- **The index** (`loreEntryIndex`) lists entries by title, and can show
  only those of one kind, those under one entry, or those still missing a
  cover, a lead picture or a caption.
- **Reading** (`loreEntryById`, `loreEntriesByIds`) gives one entry's full
  text, or a brief look at up to 50 at once. A long entry can be read one
  section at a time (`loreEntrySection`).
- **Editing** (`editLoreEntry`) changes part of an entry by quoting the
  words to replace, instead of rewriting it whole. If you saved the entry
  since the assistant read it, its edit is refused rather than undoing
  yours. It can try an edit first and see exactly what would change,
  saving nothing.
- **Comparing** (`loreRevisionDiff`) shows what changed between two
  revisions of an entry.

Each of these sees only what the account it connects as may see: an entry
hidden from that player, and secrets they have not been shown, are never in
what it reads, and it cannot tell such an entry from one that does not
exist.

It can also use pictures from your computer: ask it to use a file by name.

- **Lore entries**: as an entry's cover or the image beside its opening
  (with permission to write lore).
- **Characters and NPCs**: as a portrait or token art, replacing the one
  they had (with permission to write characters).
- **The world**: its icon, header, background or map, and **scenes**: art
  for a scene, and making it the scene's background (with permission to set
  your worlds' images and scene art). The world's images and a scene's
  background are the Game Master's to set, as in the app. A scene's
  background is never changed while that scene is on the table and the
  world is being played.

The assistant gets a one-time upload link for that one thing (it works
once, within 10 minutes, and only while you may still make that change
yourself), sends the file straight to ThunderForge, and the picture is
set. The image never passes through the conversation itself. It can also
list the pictures something already has.

### Making a picture

If you run ThunderForge's [local AI suite](local-ai-suite.md) on your own
computer, and you allowed it to generate pictures, an assistant can have
your suite make one for a lore entry, a character or NPC, the world, or a
scene: anything you could upload a picture to yourself. The picture is made
on your own graphics card, never by an outside service.

It asks with `generateImage`, follows the job with `imageGenerationJob`
(which waits up to 25 seconds for news), and, once you are happy with it,
uses it with `acceptGeneratedImage`, or throws it away with
`discardGeneratedImage`. To look at the picture first, it asks for a
link with `imageCandidateLink`: the full picture, issued only for a
picture you asked for, good for one look within 10 minutes. Nothing changes until it is used. A picture used
for a lore entry or a scene without a role arrives as an image the
assistant then sets with `setLoreEntryImagery` or `setSceneBackground`.

Your suite makes one picture at a time. If it is busy, the assistant is
told how many seconds to wait. If no suite is connected, it is told:

> No image generator is connected to your profile. Run ThunderForge's local
> AI suite and connect it under Profile → Connections.

An assistant connected as a character makes pictures for that character
only.

Some models cannot leave things out. Before asking, an assistant checks
`imageGenerationStatus`: when its `negativePrompt` is `IGNORED`, it sends no
"leave out" text and follows the `promptTips` instead, naming what should be
in the picture rather than writing "no beard". If it sends some anyway, the
picture is still made without it, and the job's `notice` says so.

### Pictures that match

Where your instance allows it, an assistant can keep a character or a place
looking the same from picture to picture, the way you can on their own pages
(see [Keeping a character the same](local-ai-suite.md#keeping-a-character-the-same)):

- **Reference sheets.** `actorReferenceSheet` reads a character's sheet and
  `updateActorReferenceSheet` corrects its description. To draw one, the
  assistant uses `generateImage` with an `ACTOR_SHEET` target and approves
  the result with `acceptGeneratedImage`; `requestActorSheetUpload` takes a
  picture you already have. A new sheet needs `depictedAs`: `WOMAN`, `MAN` or
  `SOMETHING_ELSE`, the last with your own `depictedWords` if you like. The
  assistant asks you when it does not know. `prompt` is the clothes and pose
  here, and may be empty.
- **A location's views.** `placeViews` lists them, and `addPlaceView`,
  `updatePlaceView` and `reorderPlaceViews` look after them. Each is drawn
  with a `PLACE_VIEW` target, or filled with `requestPlaceViewUpload`.
- **Painting from them.** `generateImage` takes `references`: up to three
  characters and one view. `imageGenerationStatus` suggests which fit, and
  whether the generator can use them at all. None is ever added without
  being asked for.
- **Looking first.** `pictureReferenceLink` gives a short-lived link to an
  approved reference picture.

An assistant reaches only the reference pictures you could change yourself;
for any other it gets the same answer as for one that does not exist.
Connected as a character, it has that character's sheet and no views.
Removing a sheet or a view needs the delete permission.

If a finished picture was painted from something its viewers cannot see, the
assistant is told, and must confirm before using it. If the generator is
someone else's, shared with your world, it is told that the reference
pictures will be sent to their computer, so it can tell you.

### A generator shared with a world

If someone in the world [shares their generator](local-ai-suite.md#sharing-your-generator-with-a-world),
an assistant asks through it the way you would: `imageGenerationStatus`
lists the generators open to you, and `generateImage` names one with its
`shareId`. The share's rules hold for the assistant as for you.

If you share your own generator, an assistant you allowed the
`images:share` scope can look after it for you: `pendingSharedRequests`
lists the requests waiting for your decision (with the description, while
it waits), and `approveSharedRequest` or `declineSharedRequest` decides one.
It reaches only your own shares; naming anyone else's request gets the
same answer as an id that does not exist. Connected as Game Master with
`connections:write`, it can also stop a member's share with
`stopWorldConnectionShare`, or switch sharing off for the world with
`setWorldConnectionSharing`.

Some things stay yours, whatever you allow:

- **It deletes only with your say-so.** Without the delete permission it
  removes nothing. With it, it can remove lore entries and their tags,
  items, abilities and their effects, prices, an ability from an actor,
  inventory entries, objectives, their steps and planned rewards, and
  pictures: a lore entry's (never one its text still shows), a character's
  portrait or token art, the world's own, and a scene's background. Worlds,
  scenes, collections and anyone's access are never its to remove.
- **It shows and hides nothing.** Revealing lore, an NPC or an objective
  to players, and hiding it again, is the Game Master's call.
- **It never runs the table.** Tokens, rolls, combat and turns, and the
  scene being played, are out of its reach.
- **It manages no one.** Members, invitations, sharing and settings are
  out of its reach too.

## The AI-assisted mark

Lore, characters, items, abilities, objectives and collection entries that
an assistant wrote carry a small mark, such as **AI-assisted, via Claude,
for Wren**, or **AI-assisted, edited by Mara** once a person has changed it.
Select it to see which assistant first wrote it, for whom, when, and who has
edited it since.

The mark records what came in through an assistant connection. It cannot
know about text someone wrote with an assistant elsewhere and pasted in by
hand; that arrives like anything else you type.

## Your connected assistants

**AI assistants**, under **Assistants** on **Profile → Connections** (choose
**Connections** in the header's **Menu**, or go to
`/settings/connections#assistants`), lists every assistant you have
connected: its worlds and perspectives, its permissions, when it was last
used, its recent calls, and how much it has written (in all, and this
month). Its status says **Connected** once one is, or **Not set** with a
button that leads here to how to connect one.

**Disconnect** ends a connection at once. Connecting it again asks for your
consent again.

A connection also ends by itself when:

- it goes unused for 90 days;
- you sign out everywhere, or change your password;
- you leave a world, or give up the character it connected as (for that
  world or character only);
- the world's Game Master turns off connections for assistants like it.

## What a world allows

In a world's settings, its Owner and Game Masters find **AI assistants**,
with four switches:

| Switch                                                 | Starts | What it allows                                                                                                                    |
| ------------------------------------------------------ | ------ | --------------------------------------------------------------------------------------------------------------------------------- |
| Game Masters may connect assistants                    | on     | A Game Master's assistant reads what that Game Master sees.                                                                       |
| A Game Master's assistant may write as their character | off    | A Game Master connected as their own character may write that character, and nothing else. Off, it still reads as that character. |
| Players may connect assistants                         | off    | Players' assistants read what their player sees, and nothing more.                                                                |
| Players' assistants may write                          | off    | They write only what their player may already write. Off, they still read.                                                        |

Turning a **connect** switch off ends those assistants' access to the world
within a few seconds. Turning a **write** switch off stops their writing in
the same time, and they keep reading. Players' writing needs players'
connections on.

## Bringing in a wiki

An assistant you allowed to write lore can bring a wiki, such as a Wiki.js
export, into a world you run. It works one page at a time:

1. **Pages, parents first.** Each page becomes an entry in one step, with its
   place under its parent page, its tags, its other names and whether it is
   hidden. A name another entry already uses is reported, not added.
2. **Pictures.** For each picture a page shows, it gets a one-time upload
   link, sends the file, and puts the picture's new address in the page.
3. **Links.** Once every page is in, one step turns the wiki's links between
   pages into lore links. Links to pages that were never brought in still
   become links, waiting for an entry of that name, and you are told which.
4. **Relationships** the wiki states outright, such as a "Relations" list,
   with your own kinds of relationship for any not built in. It never guesses
   relationships from the text.
5. **Session notes** become session recaps.
6. Then **Link the whole world** on the lore page, to link names the wiki
   left as plain words.

What does not carry over: the wiki's page history, its comments, its
permissions and its look.

**Running it again** updates each page you have not touched since it came
in. A page you (or anyone) edited after the import is left alone, and the
assistant is told who edited it. A page whose title clashes with an entry
the import did not make is not written at all.

## Bringing in source material

An assistant cannot send you a file, and ThunderForge reads books in your
own browser. So an assistant you allowed to "give you a link to import a
book" asks for one and hands it to you.

1. Open the link while signed in as yourself. It works for you alone, once,
   within 30 minutes; anyone else, or a second visit, is told so.
2. Your library opens, saying which world the book is for. Choose the PDF
   and import it as usual; it is read in your browser and stays on your
   account.
3. Press **Switch it on in &lt;world&gt;**. The assistant can now read the
   book's entries.

An assistant with that permission can also write entries into your
collections, marked as AI-assisted like everything else it writes.
