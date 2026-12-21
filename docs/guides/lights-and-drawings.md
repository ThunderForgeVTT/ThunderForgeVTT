# Lights and drawings

A light you placed and a drawing you made can each be changed from the board,
without picking up the tool that made it. The light menu is the Game
Master's; the drawing menu is anyone's, for the drawings they may change.

## Lights

Right-click a light's marker — the small square where the light stands.

| The menu offers         | What it does                                                |
| ----------------------- | ----------------------------------------------------------- |
| **Put it out**          | The light goes dark for everyone. Its marker stays for you. |
| **Light it**            | A light that is out burns again, at full strength.          |
| **Shine through walls** | Walls stop casting shadows in this light.                   |
| **Stop at walls**       | Walls block it again.                                       |
| **Remove this light**   | Takes it off the board.                                     |

A light a character carries — a torch on their sheet — has no marker and no
menu. Right-click the token instead; the light follows the sheet.

To change how far a light reaches, its colour or how strong it is, select it
with the **Lighting** tool.

## Drawings

Right-click a drawing where it is drawn: anywhere on a filled rectangle, on
the outline of an ellipse, along a line or a freehand stroke, or on the
letters of a text.

| The menu offers           | What it does                            |
| ------------------------- | --------------------------------------- |
| **Show to players**       | Everyone at the table sees the drawing. |
| **Hide from players**     | Only you see it.                        |
| **Remove from the board** | Takes it off the board.                 |

A drawing the Game Master makes with the Shape tool starts hidden, so you can
sketch a trap or a note to yourself before the session and show it when the
party finds it.

### Players draw too

Every player has a tool rail with **Select** and **Shapes**, so they can mark
a plan, a route or a guess on the map. What a player draws:

- is theirs. They can move, restyle and remove it; nobody else's drawing
  answers their clicks. Their right-click menu offers only **Remove from the
  board**.
- is always shown to everyone. A player cannot hide a drawing.
- goes when they delete their account.

The Game Master can change or remove any drawing, a player's included.

### Clearing the board

The **Shapes** tool's panel gives the Game Master two more buttons:

| Button                       | What it does                                                                 |
| ---------------------------- | ---------------------------------------------------------------------------- |
| **Clear all shapes**         | Removes every drawing on this scene, on every level, after asking.           |
| **Clear a player's shapes…** | Lists who drew here and how much; tick the players whose drawings should go. |

Neither touches another scene, and both are gone from every board at once.
They are not undone.

### Taking the pen away

To stop a player drawing, open the world's **Connections** page (in the
world's navigation, under Admin) and switch **Shapes** off for them under
**Player authoring tools**. Their rail drops the tool at once, without a reload, and
what they already drew stays. Switch it on again to give it back.

## Selecting several things at once

With **Select** armed, press on empty board and drag: a box follows the
pointer, and what lies wholly inside it when you let go is selected. A press
on a token, a wall or a drawing drags that thing instead, and a click on
empty board clears the selection.

- **Shift** while you let go of a box adds what is inside it to the
  selection, or takes it out if it was already selected. **Shift-click**
  does the same for one thing.
- **Drag** any selected item and the whole group moves by the same amount,
  snapped as the item you hold would be. A wall moves whole, both ends.
- **Delete** removes everything selected that you are allowed to remove.

While more than one thing is selected, the **Select bar** at the top of the
board says how many of each kind you hold, and offers **Delete**. For the
Game Master it also offers **Hidden from the table** when the group holds a
wall; see [Doors and walls](./doors-and-walls.md#hiding-a-wall-from-the-table).

The Game Master's box takes tokens, walls, lights and drawings, as the
filter in the **Select** panel allows: untick a kind and the box leaves it
alone.

A player's box takes only their own tokens that they can currently see, and
their own drawings. It never takes walls, lights, other people's tokens or
the Game Master's drawings. When a player drags a group, each token's own
path is checked against the walls: a token whose path crosses one stays
where it was, the rest move, and one notice says how many could not be
moved.

## When things overlap

One right-click is about one thing. A token comes first, then a light, then a
wall or a door, then a drawing — so a token standing on a drawing, or a door
set in one, is still what you get when you click it. The space inside an
ellipse is ordinary board: right-click there to place a token or add a light.

## On a touchscreen

Press and hold where you would right-click. See
[Playing on a touchscreen](./playing-on-a-touchscreen.md).
