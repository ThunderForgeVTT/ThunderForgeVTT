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

Then, on the first draft: "player binding would allow us to expand in the
future to ability rolls, seeing HP and all, and voice and chat activity. For
the invites we could use role bindings in Discord and server bindings to
limit who has access, configured via the bot, MCP, or the world's
connections interface. This is a new thing we might need: a Connections page
under admin, specific to each world, which would let us configure Discord and
invite the bot. A bot can be in one server with multiple worlds, but restrict
it so the bot can't serve multiple servers through one world." And: "in the
connections configuration you put the server id in and optional role id and
it tells you if it's connected; if not it provides the invite-me-to-your-
server button, and from there you can configure it further."

## Clarifications

### Session 2026-12-21

- Q: Which happenings does a newly registered world post? → A: Rolls only;
  session start and end, recaps and characters joining are off until the
  Game Master switches them on (owner, 2026-12-21; FR-060).
- Q: Can a Discord invite create an account on an invite-only instance? →
  A: No; it follows the instance's access policy (FR-041a).
- Q: Which companion actions are assistant tools? → A: Registering,
  unregistering, the role-loss choice and post choices; Discord invites and
  role limits stay out, as all membership administration does (FR-071).
- Q: Who may use the world's Connections page? → A: Any Game Master sees
  it; each card keeps its own rule: the lore repository stays Owner-only,
  Discord registration and authoring tool grants are open to any Game
  Master.
- Q: What counts as a session starting, ending, and a recap being
  published? → A: The Game Master presses Start session / End session; a
  recap is posted when the Game Master chooses "Post to Discord" on it.

### Session 2026-12-20

- Q: Must a server manager confirm in Discord after the Game Master enters
  the server id? → A: No. The companion being installed is enough (it took
  enough permission to install), and a member of the server may register
  their own world. Server administrators get a command to list and
  unregister worlds and to close registrations.
- Q: Can a Discord role ever grant Game Master? → A: Never.
- Q (2026-12-21): Does the authoring tool grants card move too? → A: Yes,
  with the lore repository. The Connections page ships together with the
  companion, not ahead of it.
- Q: What happens when someone who joined through a role loses it? → A: The
  world chooses on its Connections page (tell the GM, remove, or nothing).
- Q: Do the world's assistant settings and lore repository move to the
  Connections page in this spec? → A: The lore repository moves. Assistants
  are connections of a person's account, not of a world: a person's Discord
  link sits beside their assistants on the account's Connections page (specs
  114/118). The world's assistant policy (what assistants may do in this
  world, spec 107) stays in the world's settings.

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
It lets a Game Master register their world in a Discord server (and a channel
in it), limit by Discord role who may be invited, invite players through
Discord, lets linked players roll from Discord as their character, and posts
what the Game Master chooses about the world into that channel. Each world
gets a **Connections** page in its settings where all of this is configured.

The link between a person's Discord account and their character (the
*player binding*) is the foundation later specs build on: ability use, seeing
hit points, voice and chat activity. This spec builds the binding and rolls;
it names the rest so nothing here closes them off (see *Later, on this
foundation*). It is a relay and a
recorder, never an authority: every change it asks for is decided by the
ThunderForge server exactly as if the person had done it in the app.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - An operator turns the companion on (Priority: P1)

An operator who wants Discord for their instance creates a Discord
application, gives the companion its credentials, starts it beside their
instance, and switches the feature on in the admin settings. The admin
settings then show the companion as connected; each world's Game Master
installs it into their own Discord server from the world's Connections page.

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
   connected, the Discord application's name and how many Discord servers
   have installed it.
3. **Given** the feature is on and the companion has stopped, **When** the
   operator opens the admin settings, **Then** the card shows offline and
   since when; every Discord option in worlds says the companion is offline
   instead of failing on use.
4. **Given** the companion's Discord credentials are missing or rejected by
   Discord, **When** it starts, **Then** it reports why to the admin card
   (by a fixed reason, never the credential) and does not connect.

---

### User Story 2 - A Game Master registers a world in a Discord server (Priority: P1)

From the world's **Connections** page (or in Discord), the world's Game
Master registers the world in a Discord server where the companion is
installed and they are a member, choosing the channel where the world posts
and rolls. No confirmation inside Discord is needed: installing the companion
already took someone with enough permission in that server, and a member of
the server may register their own world there. The server's administrators
keep control: they can list the worlds registered in their server,
unregister any of them, and stop new registrations. One Discord server can
host several worlds (each in its own channel); one world is registered in at
most one Discord server.

**Why this priority**: the registration says which world a server and
channel speak for; invites, role limits, rolls and posts all hang off it.

**Independent Test**: on the Connections page, enter the server's id; the
page offers "Invite to your server"; install it; choose a channel; the world
is registered at once and the page shows the server and channel. Register a
second world in the same server in another channel: allowed. Try to register
the first world in a second server: refused, naming the server it is in. As
a server administrator in Discord, list the server's worlds and unregister
one; its Game Master sees it unregistered on the Connections page.

**Acceptance Scenarios**:

1. **Given** a world's Game Master on its Connections page, **When** they
   enter the id of a Discord server the companion is not yet in, **Then** the
   page offers "Invite to your server", which installs it there and returns
   to the page (US3).
2. **Given** the companion is in the server and the Game Master's linked
   Discord account is a member of it, **When** they register the world and
   choose a channel, **Then** it is registered at once: the channel gets a
   message naming the world and its Game Master, and the Connections page
   shows the server, the channel and when it was registered.
3. **Given** the Game Master's linked Discord account is not a member of that
   server (or they have not linked Discord), **When** they try to register,
   **Then** they are refused and told why; knowing a server's id is not
   enough.
4. **Given** a linked Game Master in a server's channel, **When** they
   register one of their worlds there from Discord, **Then** the result is
   the same as from the Connections page.
5. **Given** a world already registered in a Discord server, **When** anyone
   tries to register it in a different server, **Then** they are refused and
   told which server it is in; it must be unregistered first.
6. **Given** a Discord server already hosting one or more worlds, **When** a
   further world is registered in it, **Then** it is allowed, in a channel no
   other world uses; one channel speaks for one world.
7. **Given** a server administrator (a member holding the server-management
   permission in Discord), **When** they list the server's worlds, **Then**
   they see each registered world's name, channel and Game Master; **When**
   they unregister one, **Then** it is unregistered at once and its Game
   Master is told on the Connections page.
8. **Given** a server administrator turns new registrations off for their
   server, **When** anyone tries to register a world there, **Then** they are
   refused and told that the server's administrators closed registrations;
   worlds already registered stay.
9. **Given** a registered world, **When** its Game Master unregisters it on
   the Connections page, through their assistant or in Discord, **Then** it is
   unregistered at once and the channel is told; the world's role limits and
   post choices are kept for a later registration in the same server.

---

### User Story 3 - The world's Connections page (Priority: P1)

Each world has a **Connections** page in its settings, visible to its Game
Master, gathering the world's links to the outside: the Discord registration
(server, channel, state, role limits, post choices, role-loss choice, Discord
invites sent) and the world's lore repository. A person's own connections
(assistants, D&D Beyond, their Discord account) stay on their account's
Connections page.

**Why this priority**: every Discord setting needs one place in the app
(Constitution VIII), and the Game Master needs to see at a glance what their
world is connected to.

**Independent Test**: as Game Master, open the world's Connections page:
the Discord section shows the binding state and every setting of US2, US4,
US5 and US8, each operable there. As a player of the world, the page is not
offered. With the feature off, the Discord section is absent and the page
shows the world's other connections only.

**Acceptance Scenarios**:

1. **Given** the feature is on and the world is not bound, **When** the Game
   Master opens Connections, **Then** the Discord section asks for a Discord
   server id and, optionally, a role id, and nothing else.
2. **Given** the Game Master enters a server id, **When** the companion is
   not in that server, **Then** the page says so and shows an "Invite to
   your server" button that installs the companion there (Discord's own
   install screen) and returns to the page, which then shows it connected
   without a reload.
3. **Given** the companion is in the entered server, **When** the page checks
   it, **Then** it shows the server's name as connected and opens the
   further settings: the channel to post and roll in, role limits (starting
   with the role id entered, if any, shown by its name or as missing), post
   choices and invites, and registers the world when the Game Master picks
   the channel (US2). A Game Master who is not a member of that server is
   told so and cannot register there.
4. **Given** a server id or role id that is not a valid Discord id, **When**
   it is entered, **Then** the page says so at once and checks nothing.
5. **Given** the feature is on, **When** the Game Master opens Connections
   for a world in any later state, **Then** the Discord section shows one of: not connected (with "Invite to your
   server"), registered
   (server, channel, role limits, post choices, invites), broken (why, and
   how to fix), or companion offline (since when).
6. **Given** anything the Discord section can do, **When** the Game Master's
   own assistant asks, **Then** it can do the same through MCP, and the same
   things can be done in Discord by the Game Master where Discord allows.
7. **Given** a player or Trusted Player, **When** they look at the world's
   settings, **Then** Connections is not offered to them.

---

### User Story 4 - A Game Master invites a player through Discord (Priority: P1)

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
7. **Given** the Game Master's world is not bound, **When** they try to
   invite through Discord, **Then** they are told to connect it on the
   Connections page first.
8. **Given** the world limits invites to holders of chosen Discord roles
   (US5), **When** the Game Master picks a member, **Then** only holders are
   offered.

---

### User Story 5 - Discord roles limit who may be invited (Priority: P2)

The Game Master chooses one or more roles of the bound Discord server whose
holders may be invited to the world, and which ThunderForge role each
grants on joining (Player or Trusted Player, never Game Master). The Game
Master may also let holders of a role join by themselves: they ask in
Discord and receive their own invite. These limits are set on the
Connections page, in Discord by the Game Master, or through the Game
Master's assistant.

**Why this priority**: it is how a group already organised in Discord
("@Party", "@Players") brings that organisation into the world without
inviting people one by one, and keeps a public server's other members out.

**Independent Test**: bind the role "Party" with Player and self-join on;
a member holding "Party" asks to join in Discord, gets an invite DM, joins as
Player. A member without it is refused the self-join and does not appear in
the Game Master's invite picker.

**Acceptance Scenarios**:

1. **Given** a bound world with no role limits, **When** the Game Master
   invites, **Then** any member of the bound server can be picked (US4).
2. **Given** the world limits invites to holders of chosen roles, **When**
   the Game Master invites, **Then** only holders of those roles are offered
   and an invite to anyone else is refused, in Discord, the app and MCP alike.
3. **Given** a role allows self-join, **When** a holder asks to join in
   Discord, **Then** they receive their own single-use invite, joining with
   that role's ThunderForge role; a non-holder is told privately that they
   may not.
4. **Given** a role grants Trusted Player, **When** a holder joins through
   it, **Then** they join as Trusted Player. No role binding can grant Game
   Master.
5. **Given** a member who joined through a role later loses that role in
   Discord, **When** the companion notices, **Then** what happens is the
   world's choice on its Connections page: they stay and the Game Master is
   told with one action to remove them (the default); they are removed from
   the world automatically, their character staying in the world unclaimed;
   or nothing happens. A Game Master is never removed this way.
6. **Given** a role bound to the world is deleted in Discord, **When** the
   companion notices, **Then** the role limit is marked missing and the Game
   Master is told; no one else is let in because of it.

---

### User Story 6 - A player links their Discord account (Priority: P2)

A player links their Discord account to their ThunderForge account from
their account's Connections page (or by signing in with Discord). Linked, they can
roll in Discord as their character. They can unlink at any time.

**Why this priority**: rolls and Game Master commands in Discord need to
know who the person is; nothing else may stand in for that.

**Independent Test**: link from the account's Connections page; it shows the
Discord name. In a bound channel, a command answers as that person. Unlink;
the same command now answers "not linked".

**Acceptance Scenarios**:

1. **Given** a signed-in person, **When** they link Discord, **Then** they
   prove they hold the Discord account (through Discord's own consent
   screen), and their account's Connections page shows the Discord name and when it was
   linked.
2. **Given** a Discord account already linked to another ThunderForge
   account, **When** someone tries to link it again, **Then** they are
   refused; one Discord account belongs to one ThunderForge account.
3. **Given** a linked person, **When** they unlink, **Then** the companion
   stops acting for them at once, and nothing they did before is undone.
4. **Given** a linked person deletes their ThunderForge account, **When** the
   deletion completes, **Then** the link is gone with it.

---

### User Story 7 - A player rolls from Discord (Priority: P2)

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

### User Story 8 - The world talks in its channel (Priority: P3)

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

1. **Given** a bound world, **When** the Game Master opens the Discord
   section of its Connections page, **Then** they see each kind of post with an on/off switch; rolls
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
  (Discord does not deliver them); posts it missed follow US8 scenario 3.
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
  the new roles. The registration stays; the new Game Master may unregister it.
- **A player unlinks or leaves the world mid-roll**: a request already
  decided stands; one not yet decided is refused.
- **Two companions for one instance** (a misconfiguration): only one may be
  connected at a time; the second reports that another is connected and does
  nothing.
- **The feature is switched off while channels are bound**: bindings are
  kept but dormant; switching it back on resumes them.
- **The companion is in a server that hosts several worlds**: each world's
  rolls and posts go only to its own channel; a command in a channel no
  world uses is answered privately that the channel is not bound.
- **A character name or roll result is long**: posts are shortened to what
  Discord accepts, with a link to the full roll in ThunderForge.
- **Someone in the Discord server is not in the world**: they see public
  posts in the channel (it is the Game Master's choice to register in a channel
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
- **FR-011**: Every change the companion asks for (register, unregister, invite,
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
  on what it missed after a restart (US8 scenario 3).

**Accounts and identity**

- **FR-020**: A person MUST be able to link and unlink a Discord account from
  their account's Connections page (specs 114/118, beside their assistants
  and D&D Beyond), shown only when the feature is on, proving they hold it through Discord's
  consent screen. A Discord account MUST be linked to at most one
  ThunderForge account.
- **FR-021**: The companion MUST act for a Discord member only through their
  linked ThunderForge account, and never with more than that account may do.
  An unlinked member MAY only receive invites and be told how to link.
- **FR-022**: Linking MUST NOT require Discord to be a sign-in provider;
  when Discord sign-in is offered, signing in with Discord links the account.

**Registration**

- **FR-030**: A world MUST be bound to at most one Discord server; a Discord
  server MAY host several worlds. Within the server, each bound world MUST
  have its own channel for posts and rolls, and a channel MUST speak for at
  most one world.
- **FR-031**: The world's Game Master MUST be able to register the world in a
  Discord server where the companion is installed and their linked Discord
  account is a member, from the Connections page, in Discord or through their
  assistant, with no confirmation inside Discord. Registration MUST be
  refused when they are not a member of that server.
- **FR-032**: A server administrator (holding the server-management
  permission in that Discord server) MUST be able, in Discord, to list the
  worlds registered in their server, unregister any of them, and turn new
  registrations off and on. The world's Game Master MUST be able to
  unregister their world from the Connections page, in Discord or through
  their assistant. Unregistering takes effect at once and the other side is
  told. Role limits and post choices are kept for a later registration in the
  same server and dropped for another.
- **FR-033**: Registering MUST show the Game Master which Discord server and
  channel, and warn that everyone who can read the channel sees what is
  posted.
- **FR-034**: A binding whose channel, server or posting permission is lost
  MUST be marked broken and the Game Master told.
- **FR-035**: Each world MUST have a Connections page in its settings,
  offered to its Game Master only, from which every Discord setting of this
  spec can be seen and changed. Setup MUST start from a Discord server id and
  an optional role id: the page MUST say whether the companion is in that
  server, offer an "Invite to your server" button when it is not, and open
  the further settings (channel, role limits, posts, invites) once it is.
  The world's lore repository connection and its authoring tool grants
  (which outside tools may write to the world) MUST move to this page,
  leaving the general settings page, so that each appears in one place;
  their old addresses MUST lead to their new place. The world's
  assistant policy stays in the world's settings: assistants are connected
  to a person's account, not to a world.

**Role limits**

- **FR-036**: The Game Master MUST be able to limit Discord invites to
  holders of chosen roles of the bound server, give each bound role the
  ThunderForge role it grants on joining (Player or Trusted Player; never
  Game Master), and allow a role's holders to join by themselves. These
  MUST be settable on the Connections page, by the Game Master in Discord,
  and through the Game Master's assistant.
- **FR-037**: Role limits MUST be enforced by the server when it decides an
  invite or a self-join, by the member's roles at that moment, whatever the
  invite was asked from.
- **FR-038**: What happens when a member who joined through a role loses it
  MUST be the world's choice on its Connections page: tell the Game Master
  and offer the removal (default), remove them automatically (their
  character stays in the world, unclaimed), or nothing. A Game Master MUST
  never be removed by a Discord role change.

**Invites**

- **FR-040**: A world's Game Master MUST be able to invite a member of the
  bound Discord server, from Discord or from ThunderForge, optionally
  offering one open character. The invite MUST be an invite as specs 017 and
  027 define it (expiry, single use, burned only by a join).
- **FR-041**: The invited member MUST receive a direct message with a
  button that is theirs alone; if it cannot be delivered, the Game Master
  MUST be told and given the link to share otherwise.
- **FR-041a**: A Discord invite MUST NOT create an account where the
  instance's own access policy would not: on an instance open to sign-up
  the person may make an account and join; on an invite-only instance they
  must already have one (spec 088 FR-010 unchanged).
- **FR-042**: Joining through a Discord invite MUST link the Discord account
  when the person signs in with it (US4 scenario 3) and MUST offer the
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
  happenings are posted to the bound channel: rolls, session start and
  end, session recaps, and characters joining. A newly registered world
  posts rolls only; the other kinds are off until the Game Master switches
  them on (owner, 2026-12-21). A session starts and ends when the Game Master presses Start
  session / End session in the world (a new, simple world action, recorded
  as a world event); a recap is posted when the Game Master chooses "Post to
  Discord" on it. Posts MUST carry only what a player of the world may see.
- **FR-061**: Each happening MUST be posted at most once; after an outage the
  companion MUST post the last 24 hours' missed happenings in order and
  summarise the rest in one line.
- **FR-062**: A post that cannot be sent within an hour (rate limits, Discord
  outage) MUST be dropped and counted, not retried indefinitely.

**Parity, assistants and the table**

- **FR-070**: Everything the companion can do MUST have an app path that
  does the same (Constitution VIII): register and unregister, role limits, invite
  through Discord, choose posts, see binding state (all on the Connections
  page); rolling already has one.
- **FR-071**: Registering, unregistering, the role-loss choice and post
  choices MUST be reachable through the MCP surface for the Game Master's
  own assistant, under the same role checks. Discord invites and role
  limits administer a world's membership and MUST NOT be assistant tools,
  as no membership administration is (a named exception to Constitution
  VIII, owner's decision 2026-12-21); they are done in the app or in
  Discord.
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
- **Server binding**: a world, the one Discord server it is bound to and its
  channel there, who registered it and when, its state (registered,
  broken), and the world's post choices and role-loss choice. A server has many;
  a world has at most one.
- **Role limit**: a bound world, a Discord role of its server, the
  ThunderForge role it grants (Player or Trusted Player), and whether its
  holders may join by themselves.
- **Player binding**: a linked person's character in a bound world, as the
  companion acts for them (which character they roll as); the foundation for
  later Discord features.
- **Server settings**: per Discord server, whether new registrations are
  open; set by its administrators.
- **Companion request**: what was asked (register, unregister, invite,
  self-join, roll, settings), for which account and world, a key that makes a retry the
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
- **SC-002**: A Game Master can connect a world to a Discord server from the
  Connections page, including installing the companion, in under 2 minutes, and invite a Discord member with an offered character in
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
- **SC-009**: 0 members outside a world's role limits get in through Discord
  (checked for invite and self-join, from Discord, the app and MCP), and 0
  worlds end up bound to two Discord servers.
- **SC-008**: The companion cannot read another world's contents or any
  secret with its database access (checked by attempting each).

## Assumptions

- The operator creates and owns the Discord application and gives the
  companion its credentials; the project ships no shared bot.
- Discord's own permissions decide who is a server administrator;
  ThunderForge does not mirror Discord's permissions or roles beyond the
  role limits a Game Master chooses.
- Members can only be invited through the companion when the companion
  shares a Discord server with them (the bound one); inviting arbitrary
  Discord users is out of scope.
- Rolls from Discord are rolls only in this spec (see below).
- One channel per world keeps the first version plain; threads and several
  channels per world can follow. The one-server-per-world rule is the
  owner's and is not a simplification.
- "Server administrator" means a member holding Discord's server-management
  permission in that server; the companion reads it from Discord at the
  moment of the command.
- The 24-hour catch-up window, 7-day invite expiry and one-hour post drop are
  defaults an operator can change.
- A Trusted Player is treated as a player for binding and inviting; only the
  world's Game Master binds and invites, as only they invite in the app.
- Discord's slash commands, buttons and direct messages are available to the
  operator's application in every Discord server that installs it.

## Later, on this foundation

The owner intends these to follow (2026-12-20). They are out of scope here,
and nothing in this spec may close them off: the player binding, the
request-and-decide flow and the Connections page are their foundation.

- Using a character's abilities and resources from Discord (spending a spell
  slot, a use of Rage), as decided by the server.
- Seeing a character's hit points and conditions from Discord, to the
  person who may see them in the app.
- Voice: who is in the group's voice channel, shown at the table.
- Chat activity: relaying chosen chat between the bound channel and the
  world, under the same visibility rules.
- Discord "activities" and moving tokens from Discord.
