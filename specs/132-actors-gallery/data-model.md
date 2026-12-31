# Data Model: Actors Gallery

## Part 1: nothing new is stored

`world_actors` already has what is needed. Conversion writes these together:

| Column | To NPC | To player character |
|---|---|---|
| `is_npc` | true | false |
| `actor_type` | `npc` | `character` |
| `visible_to_players` | false | unchanged (no effect on a character) |
| `available_for_claim` | false | true; false if a player already holds it |
| `updated_at` | now | now |

Not touched: sheet, inventory, abilities, images, lore links, tokens,
`is_unique`, `art_locked`, permissions given by hand.

### Actor summary (read, never stored)

| Fact | Shape | Source |
|---|---|---|
| level | integer or none | first declared source holding a whole number |
| class | list of texts | first declared source with a non-empty value |
| race, type | text or none | as above |

Texts are trimmed; empty is none. A sheet value of the wrong kind is none.

### Lock order

Actor row first, then claim, then permissions. Every path that reads the kind
in order to write a claim, and every path that writes the kind, takes the
actor row `FOR UPDATE` first.

## Part 2: `world_actor_affiliations`

| Column | Type | Rule |
|---|---|---|
| `actor_id` | uuid | FK `world_actors`, cascade |
| `kind` | text | `home` or `faction` |
| `lore_entry_id` | uuid null | FK `world_lore_entries`, cascade |
| `text` | text null | 1 to 120 characters, trimmed |
| `created_by`, `updated_by` | uuid null | FK `users`, set null |
| `created_at`, `updated_at` | timestamptz | |

Primary key `(actor_id, kind)`. Check: exactly one of `lore_entry_id` and
`text`. Index on `lore_entry_id` for "who lives here".

Rules the server enforces: the entry is in the actor's world, is a Location
(home) or a Faction (faction), and can be read by the person setting it. An
entry that later changes kind keeps its actors.

**What a reader gets**: a text as written; an entry's id, title and slug only
if they may read it, else nothing, as if never set.
