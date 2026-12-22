//! The permissions a person grants an assistant (spec 107, research R9).
//!
//! The words are the consent page's: each says what the assistant may do,
//! in the person's terms. A write scope implies nothing else; `world:read`
//! is offered ticked. None of them reaches running the table (FR-033): no
//! scope exists for turns, rolls, tokens, combat, scenes in play, objective
//! progress or rewards, and the surface test keeps it that way.

use std::collections::BTreeSet;

pub const WORLD_READ: &str = "world:read";
pub const LORE_WRITE: &str = "lore:write";
pub const CHARACTERS_WRITE: &str = "characters:write";
pub const ITEMS_WRITE: &str = "items:write";
pub const OBJECTIVES_WRITE: &str = "objectives:write";
pub const SOURCE_WRITE: &str = "source:write";
/// Spec 111: the world's own images and scenes' art. Its own scope: no
/// other reached a world's or a scene's setup, so folding it into one would
/// hand it to connections whose people never ticked it.
pub const SCENERY_WRITE: &str = "scenery:write";
/// Spec 112: pictures made on the person's own local AI suite, for targets
/// they may upload images to. Its own scope: it uses their own hardware.
pub const IMAGES_GENERATE: &str = "images:generate";
/// Removing content the other write scopes reach. Its own scope, asked for
/// and shown on its own, so no connection made before it gains it.
pub const CONTENT_DELETE: &str = "content:delete";
/// Spec 123: a world's connections to outside services (its Discord
/// server), for its Game Master. Reading them is its own scope, not
/// `world:read`: they name servers and channels outside ThunderForge.
pub const CONNECTIONS_READ: &str = "connections:read";
/// Spec 123 (research D9): a world's connections to the outside, as its
/// Game Master: registering it in a Discord server, its sessions, what its
/// channel hears, and what happens when a member loses the Discord role they
/// joined through. Its own scope: it reaches beyond the world, to Discord.
pub const CONNECTIONS_WRITE: &str = "connections:write";

/// Spec 125 (research D13): sharing the person's image generators with
/// worlds, and deciding the requests made on them. Its own scope, asked for
/// and shown on its own (as [`CONTENT_DELETE`]): it lends their hardware, so
/// no connection made before it gains it.
pub const IMAGES_SHARE: &str = "images:share";

/// Every scope, with what the consent page says it lets an assistant do.
pub const SCOPES: &[(&str, &str)] = &[
    (WORLD_READ, "read the worlds you chose, as you see them"),
    (LORE_WRITE, "write and edit lore entries"),
    (
        CHARACTERS_WRITE,
        "write and edit characters and NPCs you may edit",
    ),
    (ITEMS_WRITE, "write and edit items and abilities"),
    (
        OBJECTIVES_WRITE,
        "write and edit objectives, their sub-tasks and planned rewards (never progress, and never granting a reward)",
    ),
    (
        SOURCE_WRITE,
        "write into your collections, and give you a link to import a book",
    ),
    (
        SCENERY_WRITE,
        "set your worlds' own images, and add art and backgrounds to scenes (never a scene in play)",
    ),
    (
        IMAGES_GENERATE,
        "generate pictures on your own local AI suite for lore, characters, worlds and scenes you may add images to, and use the ones you keep",
    ),
    (
        IMAGES_SHARE,
        "share your image generators with worlds you choose, and decide the requests made on them",
    ),
    (
        CONTENT_DELETE,
        "delete lore, items, abilities, objectives, inventory entries and images you may delete",
    ),
    (
        CONNECTIONS_READ,
        "see the Discord server and channel of worlds you run as Game Master",
    ),
    (
        CONNECTIONS_WRITE,
        "as Game Master, register your worlds in Discord servers, start and end their sessions, choose what their Discord channels hear, post recaps there, and choose what happens when a member loses the Discord role they joined through",
    ),
];

/// The scopes that only read.
pub const READS: &[&str] = &[WORLD_READ, CONNECTIONS_READ];

/// Whether a scope lets an assistant change anything.
pub fn is_write(scope: &str) -> bool {
    !READS.contains(&scope) && is_known(scope)
}

pub fn is_known(scope: &str) -> bool {
    SCOPES.iter().any(|(name, _)| *name == scope)
}

/// Parses OAuth's space-separated `scope` parameter. Duplicates collapse;
/// an unknown scope refuses the whole request, naming it, rather than
/// granting less than was asked without saying so.
pub fn parse_scopes(raw: &str) -> Result<BTreeSet<String>, String> {
    let mut scopes = BTreeSet::new();
    for scope in raw.split_ascii_whitespace() {
        if !is_known(scope) {
            return Err(format!("unknown scope `{scope}`"));
        }
        scopes.insert(scope.to_owned());
    }
    if scopes.is_empty() {
        return Err("no scope asked for".to_owned());
    }
    Ok(scopes)
}

#[cfg(test)]
#[path = "scopes_tests.rs"]
mod tests;
