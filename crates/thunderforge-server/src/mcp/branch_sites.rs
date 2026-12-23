//! Spec 121 (G5): where code outside the MCP gate acts differently for an
//! assistant, with why. ADR-121 names four places an assistant can see
//! something the web app does not (exposure, selection, the gate, wording);
//! this is the fifth: a resolver that checks the `McpCall` marker, or a
//! read made inside `auth::viewer::reading_as` for a Game Master's
//! character. Every one must narrow, attribute or serve an assistant-only
//! need; none may widen what the person could do in the app.
//!
//! `branch_sites_tests` scans the source and fails when a file's count of
//! such lines differs from this list, so a new branch is a reviewed change.

/// `(path from the repository root, lines that branch, why)`.
pub const BRANCH_SITES: &[(&str, usize, &str)] = &[
    (
        "crates/thunderforge-server/src/auth/viewer.rs",
        7,
        "Defines `reading_as` and its readers: inside it a Viewer reads as the Game Master's character (ADR-118 amendment). Narrows: the character sees what its player would.",
    ),
    (
        "crates/thunderforge-server/src/auth/world_membership.rs",
        3,
        "`is_dm_of_world`, `is_owner_of_world` and the role check answer false inside `reading_as`. Narrows: a Game Master's character connection is never the Game Master.",
    ),
    (
        "crates/thunderforge-server/src/staged_content/decide.rs",
        1,
        "`stagedContent` inside `reading_as` lists only the character's player's own pieces (spec 119 T090). Narrows.",
    ),
    (
        "crates/thunderforge-server/src/image_generation/provenance.rs",
        1,
        "A picture job's requester may use it, but not inside `reading_as`: a character connection does not inherit the Game Master's world pictures. Narrows.",
    ),
    (
        "crates/thunderforge-server/src/graphql/assistants.rs",
        2,
        "`assistantImportLink` and `assistantWorlds` answer only an assistant's call (a session has no connection to attribute or list). Assistant-only; grants nothing a session could not do in the app.",
    ),
    (
        "crates/thunderforge-server/src/graphql/sheet_import_link.rs",
        1,
        "`assistantSheetImportLink` answers only an assistant's call and attributes the link to its connection. Assistant-only; the person still imports in the app.",
    ),
    (
        "crates/thunderforge-server/src/graphql/mutations_actor_delete.rs",
        1,
        "`deleteActor` by an assistant may delete only a character no player holds or claims. Narrows.",
    ),
    (
        "crates/thunderforge-server/src/graphql/mutations_inventory.rs",
        1,
        "A quantity of zero is refused for an assistant (removal is `removeInventoryEntry`, under `content:delete`). Narrows.",
    ),
    (
        "crates/thunderforge-server/src/dndbeyond/graphql.rs",
        1,
        "Records which assistant connection started or decided an import (attribution), and holds an assistant to FR-061a in `require_sheet_link_allowed`. Attributes and narrows.",
    ),
    (
        "crates/thunderforge-server/src/image_generation/graphql.rs",
        1,
        "A picture job records the assistant connection and client that asked for it. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/image_generation/candidate_link.rs",
        1,
        "A link to look at a waiting picture is attributed to the connection that asked. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/graphql/image_assets.rs",
        1,
        "An upload ticket asked for by an assistant is attributed to its connection and carries the public origin. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/graphql/mutations_lore_images.rs",
        1,
        "A lore image upload ticket asked for by an assistant is attributed to its connection. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/graphql/lore_assistant_edit.rs",
        3,
        "`editLoreEntry` marks the entry AI-assisted when an assistant saves it, and a dry run is the same for both. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/graphql/lore_relationships.rs",
        1,
        "A relationship an assistant makes is marked AI-assisted. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/lore_events.rs",
        1,
        "Lore entries an assistant changed are marked AI-assisted (event 45). Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/graphql/mutations_staged_content.rs",
        3,
        "Spec 121 US7: an adoption made through an assistant marks the abilities and items it made AI-assisted. Attribution only; `GAME_MASTER_ONLY` in `mcp::reach` decides who may adopt.",
    ),
    (
        "crates/thunderforge-server/src/mcp/grant.rs",
        1,
        "Defines the `McpCall` marker. The gate itself.",
    ),
    (
        "crates/thunderforge-server/src/mcp/executor.rs",
        3,
        "Puts `McpCall` on every assistant request and runs a Game Master's character reads inside `reading_as`. The gate itself.",
    ),
    (
        "crates/thunderforge-server/src/mcp/provenance_extension.rs",
        2,
        "The human-edit extension skips assistant calls, whose writes the executor tags instead. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/graphql/mutations_roll.rs",
        1,
        "Spec 123: `source_of` labels a roll made through an assistant as from the assistant, so a Discord channel can say where it came from. Attribution only.",
    ),
    (
        "crates/thunderforge-server/src/sharing/graphql.rs",
        1,
        "Spec 125: `myConnectionShares` and `pendingSharedRequests` name no world for reach to check, so through an assistant each keeps to its connection's granted worlds. Narrows only.",
    ),
];
