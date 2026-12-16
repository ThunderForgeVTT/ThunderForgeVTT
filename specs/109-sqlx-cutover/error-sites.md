# Error sites the cutover must keep (T004)

Every place that turns a typed database error into a sentence, on main at
`bd603f5c`. The driver-level facts they read are pinned by
`crates/thunderforge-server/src/db_parity_errors_tests.rs`; the sentences
are pinned by the tests named here. Paths relative to
`crates/thunderforge-server/src/`.

| Site | Reads | Sentence | Pinned by |
|---|---|---|---|
| `graphql/helpers.rs` `world_write_error` | unique violation | "You already own a world with this name" | an existing `*_tests.rs` (1) |
| `graphql/mutations_compendium.rs` import | unique violation (`compendiums_owner_source_hash_unique`) | "You have already imported this file. …" | **none**: race path behind a pre-check |
| `graphql/mutations_lore_sync.rs` `insert_connection` | unique violation + constraint name contains "world" | `already_connected()` / `directory_claimed()` | **none**: race path; see finding 1 |
| `graphql/mutations_invites.rs` join | unique violation | `ALREADY_A_MEMBER_MESSAGE` | `graphql/mutations_invites_tests.rs` |
| `graphql/mutations_reroll.rs` `From<DieselError> for Refused` | unique violation | `ALREADY_REROLLED` | `graphql/mutations_reroll_tests.rs` |
| `auth/permissioned_entities.rs` | check violation (comment) | — | — |
| `graphql/mutations_worlds.rs` | not found | "This world holds authored content. …" | existing test (1) |
| `graphql/mutations_invites_membership.rs` | not found | "Target user is not a member of this world" | existing test (1) |
| `graphql/mutations_invites.rs` rotate | not found | "This link has already been revoked and cannot be rotated." | existing test (1) |
| `graphql/mutations_authoring_tools.rs` | not found | "That player is not a member of this world" | existing tests (3) |
| `graphql/queries/shape_creators.rs` | not found | "Scene not found" | existing tests (15) |

The other ~95 `NotFound` matches map to a fixed sentence without reading
anything else from the error; each area task keeps its sentence word for
word, and the area's tests and slices are the check.

## Findings (pre-existing, not changed by the cutover)

1. **`directory_claimed()` is unreachable.** `insert_connection` picks
   its sentence by `constraint_name().contains("world")`, but both unique
   constraints on `lore_repository_connections` contain it:
   `lore_repository_connections_world_id_key` and
   `lore_repository_connections_one_world_per_directory`. A directory
   another world already claimed, if it reaches the insert past the
   pre-check (a race), is reported as "already connected". Fix: match the
   name exactly (`== "lore_repository_connections_world_id_key"`). Raised
   with the owner; not changed here (FR-001: behaviour unchanged).
2. **`PolicyEffectEnum` would send the wrong labels.** It has no
   `DbValueStyle`, so Diesel would send `allow`/`deny` to a type whose labels
   are `Allow`/`Deny`. Dormant: no column of the type is read or written.
   The sqlx mapping names the labels explicitly (T018).
