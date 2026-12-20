# Feature Specification: The Discord Companion

**Feature Branch**: `123-discord-companion`

**Created**: 2026-12-20

**Status**: Draft

**Input**: Project owner, 2026-12-20, after adding a party member whose player
had not signed in yet: "could we make a discord server companion as a feature
for thunderforge allowing thunderforge to invite the player directly through
discord could that be an optional process that talks via our pg? and gets its
own deployment? that way we could have a discord rich integration since its
the most popular chat platform atm its worthwhile feature and time investment
but its bindings and all would have to be thought out in a full spec on how
it does world negotiation if it can offer rolls in discord and how it
integrates"

## Context

### What already exists, and is not respecified here

- **Spec 007** (*Configurable auth providers*): Discord is one of the sign-in
  providers an operator may configure. A person can already sign in with
  Discord when the operator has set it up.
- **Specs 017 and 027** (*Invite-to-actor selection*, *Unified access links*):
  invite links, their expiry and use limits, and the screen where a joining
  player claims a character the Game Master marked as open for claiming. A
  use is burned only when the join actually happens, in the same transaction.
- **Spec 081** (*Rolls at the table*): rolls are resolved and recorded by the
  server; everyone in the world sees a public roll; a hidden roll's numbers
  reach only the Game Master (others see that a roll happened, never its
  formula, dice or total) until the Game Master reveals it.
- **Spec 014 / 084** (*Dice engine*, *5e roll facets*): what a roll can be
  (a formula, a check, a save, an attack of a character's ability or item).
- **World events**: every change the server accepts is recorded as a world
  event, and the server tells listeners a new one exists.
- **Constitution VIII** (*Assistants and the App Do the Same Things*): this
  spec applies the same rule to Discord: nothing is possible only in Discord.

### What this spec adds

A **companion**: an optional program an operator runs beside their
ThunderForge instance, connected to the operator's own Discord application.
It lets a Game Master bind a Discord channel to a world, invite players
through Discord, lets linked players roll from Discord, and posts what the
Game Master chooses about the world into that channel. It is a relay and a
recorder, never an authority: every change it asks for is decided by the
ThunderForge server exactly as if the person had done it in the app.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - An operator turns the companion on (Priority: P1)

An operator who wants Discord for their instance creates a Discord
application, gives the companion its credentials, starts it beside their
instance, and switches the feature on in the admin settings. The admin
settings then show the companion as connected, with an "Add to Discord" link
a Discord server's administrator uses to install it.

**Why this priority**: nothing else works without it, and an instance that
does not want Discord must not change at all.

**Independent Test**: on an instance with the feature off, nothing about
Discord appears for anyone and no companion connects. Turn it on with a
running companion: the admin card shows it connected and offers the install
link. Stop the companion: the card says it is offline within a minute.

**Acceptance Scenarios**:

1. **Given** the feature is off, **When** any person uses the app, **Then**
   no Discord binding, invite, roll or post option appears anywhere, and a
   running companion does nothing but report that it is switched off.
2. **Given** the feature is on and the companion is running, **When** the
   operator opens the admin settings, **Then** the Discord card shows
   connected, the Discord application's name, how many Discord servers have
   installed it, and the install link.
3. **Given** the feature is on and the companion has stopped, **When** the
   operator opens the admin settings, **Then** the card shows offline and
   since when; every Discord option in worlds says the companion is offline
   instead of failing on use.
4. **Given** the companion's Discord credentials are missing or rejected by
   Discord, **When** it starts, **Then** it reports why to the admin card
   (by a fixed reason, never the credential) and does not connect.

---

### User Story 2 - A Game Master binds a channel to a world (Priority: P1)

A Game Master whose group plays in a Discord server binds one of its
channels to their world. Both sides must agree: someone who may manage that
Discord channel asks for the binding in Discord, and the world's Game Master
confirms it in ThunderForge (or the Game Master starts it in ThunderForge
and someone who may manage the channel confirms in Discord). Either side can
undo it at any time.

**Why this priority**: the binding says which world a channel speaks for;
invites, rolls and posts all hang off it.

**Independent Test**: in a Discord server with the companion installed, ask
to bind a channel to a world; the world's Game Master sees a pending request
in the world's settings and confirms; the channel is now bound and shows it.
Unbind from Discord; the world's settings show it unbound, and vice versa.

**Acceptance Scenarios**:

1. **Given** a Discord member who may manage a channel, **When** they ask to
   bind it, **Then** they choose among the worlds where their linked
   ThunderForge account is Game Master, and the request waits for
   confirmation; nothing is bound yet.
2. **Given** a pending request, **When** the world's Game Master confirms it
   in ThunderForge (or through their assistant), **Then** the channel is
   bound, the channel gets a message saying so and naming the world, and the
   world's settings show the Discord server and channel.
3. **Given** a pending request, **When** it is not confirmed within 24 hours,
   or is declined, **Then** it lapses and nothing is bound.
4. **Given** a Game Master starts a binding in ThunderForge, **When** they
   pick a Discord server where the companion is installed and that they are
   in, **Then** they receive a one-time code; it binds only when entered in
   that server's channel by someone who may manage that channel, within
   24 hours.
5. **Given** a bound channel, **When** someone who may manage it unbinds it
   in Discord, or the world's Game Master unbinds it in ThunderForge,
   **Then** it is unbound at once on both sides, and the other side is told.
6. **Given** a channel already bound to a world, **When** someone asks to
   bind it to another world, **Then** they are refused and told which world
   it is bound to; one channel speaks for one world. A world may be bound to
   at most one channel.
7. **Given** a Discord member whose Discord account is not linked to a
   ThunderForge account, **When** they ask to bind, **Then** they are told to
   link their account first and given where to do it.

---

### User Story 3 - A Game Master invites a player through Discord (Priority: P1)

A Game Master picks a member of the bound Discord server and invites them to
the world, optionally offering a particular open character. The member gets
a direct message with a button; it takes them to sign in (with Discord, when
the instance offers it) or create an account, joins them to the world and,
if a character was offered and is still open, lets them claim it.

**Why this priority**: it is what the owner asked for first: a party member
who has not signed in yet (Kalas, 2026-12-20) can be brought in from where
the group already talks.

**Independent Test**: as Game Master, invite a Discord member who has never
used the instance, offering an open character. As that member, follow the
message's button, sign in with Discord, and land in the world holding the
offered character. The invite cannot be used a second time.

**Acceptance Scenarios**:

1. **Given** a bound world, **When** its Game Master invites a member of
   that Discord server (in Discord or in ThunderForge), **Then** that member
   receives a direct message naming the world and the inviting Game Master,
   with a button that is theirs alone.
2. **Given** the invite offered an open character, **When** the member joins
   and the character is still open, **Then** they land on the claim screen
   with that character first and selected; if someone else claimed it
   meanwhile, they see the other open characters as any joining player does.
3. **Given** the member signs in with the Discord account the invite was
   sent to, **When** they join, **Then** that Discord account is linked to
   their ThunderForge account as part of the same step.
4. **Given** the member follows the button but signs in with a different
   account, **When** they join, **Then** they still join (the invite was for
   them), and they are offered, not forced, to link the Discord account.
5. **Given** a Discord invite, **When** it is used, expires (7 days by
   default, the Game Master may choose shorter) or is withdrawn, **Then** its
   button stops working and says why; it is burned only by an actual join,
   as every invite is.
6. **Given** the member does not accept direct messages from the server,
   **When** the Game Master invites them, **Then** the Game Master is told
   the message could not be delivered and given the invite link to pass on
   another way.
7. **Given** the Game Master is in no bound world, **When** they try to
   invite, **Then** they are told to bind a channel first.

---

### User Story 4 - A player links their Discord account (Priority: P2)

A player links their Discord account to their ThunderForge account from
their account settings (or by signing in with Discord). Linked, they can
roll in Discord as their character. They can unlink at any time.

**Why this priority**: rolls and Game Master commands in Discord need to
know who the person is; nothing else may stand in for that.

**Independent Test**: link from account settings; the account shows the
Discord name. In a bound channel, a command answers as that person. Unlink;
the same command now answers "not linked".

**Acceptance Scenarios**:

1. **Given** a signed-in person, **When** they link Discord, **Then** they
   prove they hold the Discord account (through Discord's own consent
   screen), and their account settings show the Discord name and when it was
   linked.
2. **Given** a Discord account already linked to another ThunderForge
   account, **When** someone tries to link it again, **Then** they are
   refused; one Discord account belongs to one ThunderForge account.
3. **Given** a linked person, **When** they unlink, **Then** the companion
   stops acting for them at once, and nothing they did before is undone.
4. **Given** a linked person deletes their ThunderForge account, **When** the
   deletion completes, **Then** the link is gone with it.

---

### User Story 5 - A player rolls from Discord (Priority: P2)

A linked player in a bound channel rolls as their character: a formula, or
one of their character's checks, saves or attacks. The server resolves and
records the roll exactly as an in-app roll; it appears in the channel and on
the table, and hidden rolls stay hidden.

**Why this priority**: it is the most asked-for Discord feature in
tabletop groups, and it must not become a second, unchecked dice engine.

**Independent Test**: a linked player rolls "Stealth" in the bound channel;
the channel shows the result with the character's name and dice; the
world's roll feed in ThunderForge shows the same roll with the same total.
A Game Master's hidden roll from Discord shows only "the Game Master rolled"
in the channel, and the real numbers reach the Game Master alone.

**Acceptance Scenarios**:

1. **Given** a linked player with one claimed character in the bound world,
   **When** they roll a check, save, attack or formula, **Then** the server
   resolves it for that character with the same rules as in the app, records
   it once, and the channel and the table show the same result.
2. **Given** a player who holds several characters in the world, **When**
   they roll, **Then** they choose which one; their last choice is
   remembered for the next roll.
3. **Given** a player rolls a hidden roll (Game Master's eyes only), **When**
   it resolves, **Then** the channel shows that a hidden roll happened and
   nothing of its formula, dice or total; the Game Master sees the real roll
   in ThunderForge and, when they are linked, in a direct message.
4. **Given** the Game Master reveals a hidden roll in ThunderForge, **When**
   it is revealed, **Then** the channel shows it as revealed.
5. **Given** a person who is not linked, is not a member of the bound world,
   or holds no character the roll needs, **When** they try to roll, **Then**
   only they see the refusal and why (a private reply), and nothing is
   recorded.
6. **Given** the world is paused or the person has lost their role since
   linking, **When** they roll, **Then** they are refused exactly as the app
   would refuse them.
7. **Given** a roll is asked for, **When** the server has not answered
   within 10 seconds, **Then** the person is told it is taking longer and
   the result is posted when it comes; a request is never resolved twice.

---

### User Story 6 - The world talks in its channel (Priority: P3)

The Game Master chooses which of the world's happenings are posted to the
bound channel: session start and end, a session recap when published, rolls
(on by default), and characters joining. Nothing is posted that the
channel's members could not see in the app.

**Why this priority**: it makes the channel feel like part of the table, but
the table works without it.

**Independent Test**: turn on "session recaps"; publish a recap; the channel
gets it with a link to the world. Turn it off; the next recap is not posted.
A hidden lore entry or Game Master-only note never appears.

**Acceptance Scenarios**:

1. **Given** a bound world, **When** the Game Master opens its Discord
   settings, **Then** they see each kind of post with an on/off switch; rolls
   are on, everything else is off until chosen.
2. **Given** a kind of post is on, **When** it happens in the world, **Then**
   the channel gets one message for it, within 10 seconds while the
   companion is online, carrying only what a player of the world may see.
3. **Given** the companion was offline when things happened, **When** it
   comes back, **Then** it posts what it missed from the last 24 hours, in
   order, once each, and says it was catching up; older happenings are
   skipped and counted in one line.

---

### Edge Cases

- **Companion offline**: Discord commands get no answer from it; in
  ThunderForge every Discord option says the companion is offline and since
  when. Requests asked for while it was offline are not queued in Discord
  (Discord does not deliver them); posts it missed follow US6 scenario 3.
- **Discord rate limits**: the companion waits as Discord asks and keeps
  order within a channel; a post that still cannot be sent within an hour is
  dropped and counted, never retried forever.
- **The companion is removed from a Discord server, or its channel is
  deleted, or it loses permission to post**: the binding is marked broken,
  the world's Game Master is told in ThunderForge, and nothing is retried
  until it is fixed or unbound.
- **The world is deleted**: its binding is removed and the channel is told
  once that the world is gone.
- **The Game Master transfers the world or is demoted**: requests are checked
  against roles when decided, never when asked, so the next command follows
  the new roles. The binding stays; the new Game Master may unbind it.
- **A player unlinks or leaves the world mid-roll**: a request already
  decided stands; one not yet decided is refused.
- **Two companions for one instance** (a misconfiguration): only one may be
  connected at a time; the second reports that another is connected and does
  nothing.
- **The feature is switched off while channels are bound**: bindings are
  kept but dormant; switching it back on resumes them.
- **A character name or roll result is long**: posts are shortened to what
  Discord accepts, with a link to the full roll in ThunderForge.
- **Someone in the Discord server is not in the world**: they see public
  posts in the channel (it is the Game Master's choice to bind a channel
  those people can read), but can do nothing in the world. The binding
  screen warns the Game Master that everyone who can read the channel sees
  what is posted.

## Requirements *(mandatory)*

### Functional Requirements

**Optional and separate**

- **FR-001**: The companion MUST be off unless an operator turns it on, by
  a runtime switch in the admin settings (a feature card like the other
  integrations) with an environment variable that, when set off, wins. With
  it off, no Discord option is shown anywhere and the companion acts on
  nothing.
- **FR-002**: The companion MUST run as its own program with its own
  deployment, separate from the ThunderForge server, so that an instance
  without it runs exactly as today and its failure cannot stop the server.
- **FR-003**: The companion MUST hold the Discord application's credentials
  itself; the ThunderForge server MUST NOT need or store the bot's token.
  An operator brings their own Discord application; one companion serves one
  instance.
- **FR-004**: The companion MUST report its state (connected, offline since,
  switched off, credentials refused, another companion connected) to the
  admin card without the card ever showing a credential.

**How it talks to ThunderForge**

- **FR-010**: The companion MUST exchange information with ThunderForge only
  through the instance's database: it reads what it is allowed to post and
  writes requests; it MUST NOT call the server over the network, and the
  server MUST NOT gain a new public endpoint for it.
- **FR-011**: Every change the companion asks for (bind, unbind, invite,
  roll, settings) MUST be written as a request that the ThunderForge server
  decides with the same rules, role checks and records as the same action in
  the app, including pause, membership and hidden-roll rules. The companion
  MUST NOT change world data itself.
- **FR-012**: Each request MUST carry the ThunderForge account it acts for
  (from the linked Discord account) and MUST be decided once; asking twice
  (a Discord retry) MUST NOT produce two outcomes.
- **FR-013**: The companion's database access MUST be limited to what this
  spec needs: reading the outcomes of its own requests, the bindings and the
  world happenings it may post (filtered to what a player of the world may
  see), and writing requests and its own state. It MUST NOT be able to read
  other worlds' contents, accounts' credentials, secrets or hidden rolls'
  numbers except as a hidden roll's outcome addressed to that world's Game
  Master.
- **FR-014**: The companion MUST learn of new outcomes and happenings
  promptly (within 10 seconds) without polling the server, and MUST catch up
  on what it missed after a restart (US6 scenario 3).

**Accounts and identity**

- **FR-020**: A person MUST be able to link and unlink a Discord account from
  their ThunderForge account settings, proving they hold it through Discord's
  consent screen. A Discord account MUST be linked to at most one
  ThunderForge account.
- **FR-021**: The companion MUST act for a Discord member only through their
  linked ThunderForge account, and never with more than that account may do.
  An unlinked member MAY only receive invites and be told how to link.
- **FR-022**: Linking MUST NOT require Discord to be a sign-in provider;
  when Discord sign-in is offered, signing in with Discord links the account.

**Binding**

- **FR-030**: A binding MUST tie exactly one Discord channel to exactly one
  world and MUST need both sides: a person who may manage that channel in
  Discord and the world's Game Master in ThunderForge. Either side MAY start
  it; the other confirms within 24 hours, or it lapses.
- **FR-031**: Either side MUST be able to unbind at any time; unbinding takes
  effect at once and both sides are told.
- **FR-032**: Binding MUST show the Game Master which Discord server and
  channel, and warn that everyone who can read the channel sees what is
  posted.
- **FR-033**: A binding whose channel, server or posting permission is lost
  MUST be marked broken and the Game Master told.

**Invites**

- **FR-040**: A world's Game Master MUST be able to invite a member of the
  bound Discord server, from Discord or from ThunderForge, optionally
  offering one open character. The invite MUST be an invite as specs 017 and
  027 define it (expiry, single use, burned only by a join).
- **FR-041**: The invited member MUST receive a direct message with a
  button that is theirs alone; if it cannot be delivered, the Game Master
  MUST be told and given the link to share otherwise.
- **FR-042**: Joining through a Discord invite MUST link the Discord account
  when the person signs in with it (US3 scenario 3) and MUST offer the
  linking otherwise.
- **FR-043**: An offered character MUST be shown first and selected on the
  claim screen while it is still open; the offer MUST NOT reserve it.

**Rolls**

- **FR-050**: A linked member of the bound world MUST be able to roll a
  formula, or one of their character's checks, saves or attacks, from the
  bound channel; the server MUST resolve and record it exactly as an in-app
  roll, as that character.
- **FR-051**: A roll's result MUST appear in the channel and on the table
  with the same total and dice; hidden rolls MUST follow spec 081: the
  channel never receives a hidden roll's formula, dice or total until the
  Game Master reveals it.
- **FR-052**: A refused roll MUST be answered privately to the person who
  asked, with the reason, and nothing recorded.
- **FR-053**: Rolls asked from Discord MUST be marked as coming from Discord
  in the world's roll feed.

**Posts**

- **FR-060**: The Game Master MUST be able to choose which kinds of world
  happenings are posted to the bound channel: rolls (on by default),
  session start and end, published session recaps, and characters joining
  (off by default). Posts MUST carry only what a player of the world may see.
- **FR-061**: Each happening MUST be posted at most once; after an outage the
  companion MUST post the last 24 hours' missed happenings in order and
  summarise the rest in one line.
- **FR-062**: A post that cannot be sent within an hour (rate limits, Discord
  outage) MUST be dropped and counted, not retried indefinitely.

**Parity, assistants and the table**

- **FR-070**: Everything the companion can do MUST have an app path that
  does the same (Constitution VIII): bind and unbind, invite through Discord,
  choose posts, see binding state; rolling already has one.
- **FR-071**: Binding confirmation, unbinding, Discord invites and post
  choices MUST be reachable through the MCP surface for the Game Master's own
  assistant, under the same role checks.
- **FR-072**: The companion MUST NOT decide rules, narrate, or generate text
  about the game; it relays commands and posts records (never an AI Game
  Master).

**Privacy and telemetry**

- **FR-080**: The companion MUST NOT store Discord message content. It MAY
  keep Discord ids (server, channel, member, message) needed to answer,
  bind, deduplicate and edit its own posts, and MUST delete them with the
  binding, link or world they belong to.
- **FR-081**: Telemetry MUST follow Constitution VII: counts by fixed reason
  only (requests by kind and outcome, posts sent and dropped, connection
  state), never a Discord id, name, channel, world or message.
- **FR-082**: The operator's guide MUST say what the companion stores, what
  it posts, and that Discord sees everything posted to a channel.

### Key Entities

- **Discord link**: a ThunderForge account's verified Discord account; one to
  one; when linked.
- **Channel binding**: a world, a Discord server and channel, who started and
  who confirmed it, its state (pending, bound, broken, lapsed), and the
  world's post choices.
- **Companion request**: what was asked (bind, unbind, confirm, invite,
  roll, settings), for which account and world, a key that makes a retry the
  same request, and the server's decision (accepted with its outcome, or
  refused with a reason).
- **Companion state**: whether a companion is connected, since when, its
  Discord application's name, how many Discord servers have installed it,
  and its last fixed-reason error.
- **Discord invite**: an invite of specs 017/027, plus the Discord member it
  was sent to and the character it offered.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An instance with the feature off behaves byte-for-byte as
  before for every person: no Discord option is shown, and its existing
  end-to-end suite passes unchanged.
- **SC-002**: A Game Master can bind a channel to a world in under 2 minutes
  from both sides, and invite a Discord member with an offered character in
  under 30 seconds.
- **SC-003**: A Discord member who has never used the instance can go from
  the invite message to playing the offered character in under 3 minutes.
- **SC-004**: 100% of rolls asked from Discord show the same total and dice
  in the channel and on the table; 0 hidden-roll formulas, dice or totals
  reach the channel before a reveal.
- **SC-005**: A roll's result is in the channel within 3 seconds of the
  command for 95% of rolls while both programs are healthy.
- **SC-006**: 0 actions succeed through the companion that the same person
  could not do in the app (checked for every request kind against each role:
  Game Master, Trusted Player, Player, non-member, unlinked).
- **SC-007**: Stopping the companion for an hour loses no recorded world data
  and leaves the server fully usable; on restart it posts the missed
  happenings once each.
- **SC-008**: The companion cannot read another world's contents or any
  secret with its database access (checked by attempting each).

## Assumptions

- The operator creates and owns the Discord application and gives the
  companion its credentials; the project ships no shared bot.
- Discord's own permissions decide who "may manage a channel" (the channel
  management permission in that server); ThunderForge does not mirror
  Discord roles.
- Members can only be invited through the companion when the companion
  shares a Discord server with them (the bound one); inviting arbitrary
  Discord users is out of scope.
- Rolls from Discord are rolls only. Spending hit points, using abilities,
  moving tokens, chat relay between Discord and the app, voice, and Discord
  "activities" are out of scope for this spec and can follow it.
- One channel per world and one world per channel keeps the first version
  plain; threads and several channels per world can follow.
- The 24-hour catch-up window, 7-day invite expiry and one-hour post drop are
  defaults an operator can change.
- A Trusted Player is treated as a player for binding and inviting; only the
  world's Game Master binds and invites, as only they invite in the app.
- Discord's slash commands, buttons and direct messages are available to the
  operator's application in every Discord server that installs it.
