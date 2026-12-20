# Bringing a character in from D&D Beyond

If your character lives on D&D Beyond, you can bring it in from its link
instead of downloading the PDF yourself. Your ThunderForge server downloads
that one sheet when you ask, reads it, and shows you the same review as
[bringing a sheet in](bringing-a-character-in.md). Nothing changes until you
accept.

This is something your server's administrator switches on. If you don't see
it, it is off on your server.

## Before the first import: your username

1. Open your profile menu → **Connections** → **D&D Beyond**, under
   **Accounts at other services**. Until you save a username its status
   says **Not set**; **Add your username** takes you to the box.
2. Type your D&D Beyond username and press **Save**. The status turns
   **Connected**. If D&D Beyond later refuses a saved sign-in, it says
   **Needs attention**, and **Replace the sign-in** takes you to the box
   to paste a new one.

The username is how a character link is turned into the sheet's address.
Change or remove it there at any time; removing it also deletes a saved
sign-in (below). Characters you already imported stay as they are.

## Before the first import of a character: export its PDF

D&D Beyond makes a character's sheet PDF only when someone asks for it.
Until then there is nothing at the address ThunderForge downloads from, and
the import stops with "D&D Beyond hasn't made this sheet's PDF yet". Once,
for each character:

1. Open the character on D&D Beyond and select the **anvil icon**.
2. Choose **What's Next**.
3. Choose **Export as PDF**.

Then paste the character's link into ThunderForge, as below. After a level
up, export again before you resync, so the PDF has the new level.

If the import still says the sheet isn't there, the character is probably
private: make it public on D&D Beyond, or see [Private
characters](#private-characters). Also check the link, and your username on
**Connections**.

**Game Masters bringing in a player's character.** The download uses your
own D&D Beyond username, not the player's. That reaches characters in your
D&D Beyond campaign, once their PDF has been exported.

## Importing a character

You need a character you may edit in the world: one you claimed, or one
your Game Master made for you to fill in.

1. Open the character, switch to **Edit**, and press **Upload sheet** in
   the **Sheet** panel.
2. Under **From D&D Beyond**, paste the character's link, such as
   `https://www.dndbeyond.com/characters/123456789`, and press **Download
   the sheet**.
3. The page shows where it is: waiting, downloading, reading. You can leave
   and come back; the import waits for you.
4. Review what the sheet will write, then **Accept** or **Decline**.

A review waits 30 minutes. After that it expires, and you start again.

### Filling a placeholder

If your Game Master made a placeholder for you (a name, a picture, a few
lines), the import fills it. The name is a row in the review: keep the
placeholder's, take the sheet's, or type another. Tick **Clear it** under
the character's description to drop the placeholder's text. Your claim and
the character's pictures stay as they are, and your Game Master can roll the
import back, description included.

## Keeping it up to date: resync

After an import, the character remembers its D&D Beyond link. When you
level up on D&D Beyond, export the PDF again (anvil icon, **What's Next**,
**Export as PDF**), then open the character in edit mode and press **Resync
from D&D Beyond**: the sheet is downloaded again, and the review shows only what
changed. You can change or clear the link in the character's **Sheet**
panel, in edit mode.

Resync is something you do. ThunderForge never checks D&D Beyond on its own.

### What stays your character's own

Many characters bring in the same things: an Unarmed Strike, Fire Bolt,
Unarmored Defense. The world keeps one of each for the Game Master to
approve, and your character keeps what is yours beside it:

- **Your attack numbers.** Your to-hit, damage and save DC, as your sheet
  prints them. Your attacks roll your numbers, not the first character's
  who brought the attack in.
- **Your text.** D&D Beyond writes your own numbers into a feature's text
  ("your AC equals 17"), and what you chose into a feature's choices (the
  weapons you mastered). Your character's list of abilities shows that
  text, and the Game Master is asked to approve the rule once.

A character brought in before this was in place may show another
character's numbers. Resync it, or bring its sheet in again: the import
puts its own numbers back, and adds nothing twice.

Some things the sheet doesn't print. It prints no uses for a Barbarian's
Rage, so the import takes them from the Barbarian table for your level and
marks them for you to check in the review.

## Private characters

A public character needs nothing more. For a private one, ThunderForge needs
your D&D Beyond sign-in, the `CobaltSession` cookie your browser holds for
dndbeyond.com:

1. Sign in to dndbeyond.com in your browser.
2. Open the browser's developer tools → Storage (or Application) → Cookies →
   `https://www.dndbeyond.com`, and copy the value of `CobaltSession`.
3. Paste it under **Private characters** on Connections → D&D Beyond, and
   press **Save sign-in**.

Know what this is: **it is your full sign-in to D&D Beyond**. ThunderForge
stores it encrypted, uses it only to download a sheet you asked for, never
shows it again (only its last four characters and when it was saved, used or
refused), never puts it in a log, and never hands it to an AI assistant.
Remove it under **Private characters** whenever you like. It is also deleted
when you remove the connection or delete your account. Your data export says
that one is stored, but does not contain it.

It stops working when D&D Beyond signs you out. The import then fails with
"Sign-in to D&D Beyond expired: update it on Connections.", and you paste a
fresh one.

If your server's administrator has not set a master key, the page says sign-ins
cannot be stored there. Public characters still import.

## AI assistants

An [AI assistant](ai-assistants.md) you connected can start an import, read
its review with you, show you the plan (what will change, what it
overwrites and what stays in play), and apply it once you have seen it. A player's
assistant may do that only for that player's own claimed character. An
import an assistant applied is marked as AI-assisted, and can be rolled back
like any other. A Game Master can ask their own assistant, connected as the
Game Master, to roll a character back to before an import, so a bad import
can be undone and done again; what the table has spent in play stays. A
player's assistant cannot, nor can a Game Master's assistant connected as
their character. Assistants never see or set your D&D Beyond sign-in.

Spells, features and gear new to the world arrive staged, awaiting the Game
Master. An assistant reads them too: a character's staged links, and the
pieces waiting in the world (a player's assistant sees only what that player
brought). Taking a piece into the world stays the Game Master's decision.
A Game Master can make it themselves in the app, or ask their own assistant
to adopt a piece, or everything one player has waiting; the assistant adopts
only what it is asked to. Only the Game Master's own assistant, connected as
the Game Master, can do this: a player's assistant cannot, nor can a Game
Master's assistant connected as their character, and it needs permission to
write items and abilities. What it adopts is marked as AI-assisted.
Declining a piece, or taking a declined one back, is done in the app.

## D&D Beyond's terms and your privacy

D&D Beyond's terms limit automated access to their site. ThunderForge
downloads a sheet only when a person asks, one character at a time, with
limits (three imports at once and ten an hour for each person), and it says
who it is ("ThunderForgeVTT sheet import"). It downloads only the sheet PDF,
from `www.dndbeyond.com`, and nothing else.

Your server's [telemetry](telemetry.md) counts imports by outcome and a fixed
reason, never a username, link or character.
