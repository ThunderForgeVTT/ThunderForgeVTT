# Quickstart: check it by hand

1. `pnpm dev` with a server, or `pnpm e2e:actors-gallery`.
2. A 5e world with two players, one of whom has a character, one spare
   character, and three NPCs, one hidden.
3. As the Game Master open **Actors**: the spare character comes first,
   marked "Unassigned". Tap "Unassigned characters": only it remains.
4. Its menu, "Turn into an NPC". As a player, reload Actors: it is gone.
5. Turn it back. The player without a character can pick it at once.
6. While assigned, "Turn into an NPC" can't be used, and `convertActor` is
   refused.
7. Combine search, class and level; reload; the same actors show. Open the
   address as a player: no hidden NPC.
8. Switch to the table, hide portraits, reload: both stay.
9. Open `/world/:id/npcs`: Actors opens on NPCs.
10. On the overview, tap someone in "The party": their page opens.
11. Part 2: set a Location as home town for two actors; its lore page lists
    them. Hide the entry: a player sees no home town.
