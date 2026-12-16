//! Which worlds a tool call reaches, and whether the connection may reach
//! them (spec 107, research R5 and R10).
//!
//! Every id in a call's arguments is mapped to its world before the call
//! runs, from a fixed table of id kinds. A world outside the grant refuses
//! the call, naming only the id the assistant sent; a world whose Game
//! Master has not allowed this kind of connection, or writing, refuses it
//! with words the assistant can repeat. An id-like argument of a kind the
//! table does not know refuses the call too: failing closed, so a new
//! argument cannot quietly reach past the grant (the surface test fails the
//! build for such an argument on any tagged field).

use std::collections::{BTreeMap, BTreeSet};

use diesel::prelude::*;
use serde_json::Value;
use uuid::Uuid;

use super::grant::{McpGrant, Perspective, WorldCapabilities};
use crate::schema::{
    scenes, world_abilities, world_ability_effects, world_actor_abilities, world_actor_inventory,
    world_actors, world_item_effects, world_items, world_lore_entries, world_lore_revisions,
    world_objective_rewards, world_objective_tasks, world_objectives,
};

/// The kinds of id an exposed argument may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IdKind {
    World,
    Scene,
    Actor,
    LoreEntry,
    Item,
    Ability,
    Objective,
    Task,
    LoreRevision,
    /// Spec 108: an image uploaded to a lore entry (cover or lead).
    LoreImage,
    /// Spec 108: a world's own kind of lore entry.
    LoreKind,
    /// Spec 108: another name an entry answers to.
    LoreAlias,
    /// Spec 108: a session's recap.
    SessionRecap,
    ItemEffect,
    AbilityEffect,
    PlannedReward,
    InventoryEntry,
    /// An ability attached to an actor.
    ActorAbility,
    /// Belongs to an account, not a world (collections, compendiums): the
    /// resolvers already confine it to the person.
    AccountScoped,
}

/// Argument and input-field names, singular; a list form adds `s`.
pub const ID_KINDS: &[(&str, IdKind)] = &[
    ("worldId", IdKind::World),
    ("sceneId", IdKind::Scene),
    ("placeSceneId", IdKind::Scene),
    ("actorId", IdKind::Actor),
    ("giverActorId", IdKind::Actor),
    ("npcId", IdKind::Actor),
    ("characterId", IdKind::Actor),
    ("loreEntryId", IdKind::LoreEntry),
    // Spec 108: `linkLoreMention`'s two entries.
    ("sourceEntryId", IdKind::LoreEntry),
    ("targetEntryId", IdKind::LoreEntry),
    ("placeLoreEntryId", IdKind::LoreEntry),
    ("entryId", IdKind::LoreEntry),
    ("itemId", IdKind::Item),
    ("abilityId", IdKind::Ability),
    ("objectiveId", IdKind::Objective),
    ("taskId", IdKind::Task),
    ("inventoryEntryId", IdKind::InventoryEntry),
    ("collectionId", IdKind::AccountScoped),
    ("compendiumId", IdKind::AccountScoped),
];

/// Tools whose top-level argument is a bare `id`, and what it names. A
/// bare `id` anywhere else is unknown and refuses the call.
pub const BARE_ID: &[(&str, IdKind)] = &[
    ("world", IdKind::World),
    ("compendium", IdKind::AccountScoped),
    ("objective", IdKind::Objective),
    ("updateObjective", IdKind::Objective),
    ("updatePlannedReward", IdKind::PlannedReward),
    ("deleteObjective", IdKind::Objective),
    ("removePlannedReward", IdKind::PlannedReward),
    ("updateLoreKind", IdKind::LoreKind),
    ("updateSessionRecap", IdKind::SessionRecap),
    ("deleteLoreKind", IdKind::LoreKind),
    ("deleteSessionRecap", IdKind::SessionRecap),
];

/// Names that mean one thing in one tool only, wherever they sit in its
/// arguments: a `parentId` is a lore entry only to `moveLoreEntry`, and a
/// bare `ids` list names objectives to one tool and tasks to another.
pub const TOOL_ID_KINDS: &[(&str, &str, IdKind)] = &[
    ("moveLoreEntry", "parentId", IdKind::LoreEntry),
    ("restoreLoreRevision", "revisionId", IdKind::LoreRevision),
    // Spec 108: a cover or lead is an image already on the entry.
    ("setLoreEntryImagery", "coverAssetId", IdKind::LoreImage),
    ("removeLoreAlias", "aliasId", IdKind::LoreAlias),
    ("setLoreEntryImagery", "leadAssetId", IdKind::LoreImage),
    ("updateItemEffect", "effectId", IdKind::ItemEffect),
    ("updateAbilityEffect", "effectId", IdKind::AbilityEffect),
    ("reorderObjectives", "ids", IdKind::Objective),
    ("reorderObjectiveTasks", "ids", IdKind::Task),
    // A multiattack names abilities (of the same world, the resolver says).
    ("setItemAttack", "multiattack", IdKind::Ability),
    ("setAbilityAttack", "multiattack", IdKind::Ability),
    ("removeItemEffect", "effectId", IdKind::ItemEffect),
    ("removeAbilityEffect", "effectId", IdKind::AbilityEffect),
    ("detachAbilityFromActor", "entryId", IdKind::ActorAbility),
];

/// [`kind_of`] for one tool: its own names ([`TOOL_ID_KINDS`]) first.
pub fn tool_kind_of(tool: &str, key: &str) -> Option<IdKind> {
    TOOL_ID_KINDS
        .iter()
        .find(|(t, k, _)| *t == tool && *k == key)
        .map(|(_, _, kind)| *kind)
        .or_else(|| kind_of(key))
}

pub fn kind_of(key: &str) -> Option<IdKind> {
    let singular = key.strip_suffix('s').filter(|k| k.ends_with("Id"));
    ID_KINDS
        .iter()
        .find(|(name, _)| *name == key || Some(*name) == singular)
        .map(|(_, kind)| *kind)
}

/// Id-shaped arguments that reach nothing: each is compared with the
/// content's own state by its resolver, so another world's value only
/// fails the comparison.
pub const NOT_REACHING: &[&str] = &[
    // `updateLoreEntry`'s edit-conflict check against the entry's current
    // revision.
    "expectedCurrentRevisionId",
    // A game system's name (`dnd5e`), checked against the world's own.
    "gameSystemId",
];

/// Whether a name looks like it carries an id, so an unknown one is noticed.
pub fn looks_like_id(key: &str) -> bool {
    key == "id" || key.ends_with("Id") || key.ends_with("Ids")
}

/// Every id in a call's arguments, with its kind.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ids {
    pub known: BTreeSet<(IdKind, Uuid)>,
    /// Id-like names the table does not know, or values that are not ids.
    pub unknown: BTreeSet<String>,
}

pub fn collect_ids(args: &Value) -> Ids {
    let mut ids = Ids::default();
    walk("", args, &mut ids);
    ids
}

/// [`collect_ids`] for one tool, whose top-level `id` [`BARE_ID`] may name.
pub fn collect_tool_ids(tool: &str, args: &Value) -> Ids {
    let bare = BARE_ID
        .iter()
        .find(|(name, _)| *name == tool)
        .map(|(_, kind)| *kind);
    match (bare, args) {
        (Some(kind), Value::Object(map)) if map.contains_key("id") => {
            let mut rest = map.clone();
            let id = rest.remove("id").unwrap_or(Value::Null);
            let mut ids = Ids::default();
            walk(tool, &Value::Object(rest), &mut ids);
            take_ids("id", kind, &id, &mut ids);
            ids
        }
        _ => {
            let mut ids = Ids::default();
            walk(tool, args, &mut ids);
            ids
        }
    }
}

fn walk(tool: &str, value: &Value, ids: &mut Ids) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                if NOT_REACHING.contains(&key.as_str()) {
                    continue;
                }
                let own = TOOL_ID_KINDS.iter().any(|(t, k, _)| *t == tool && k == key);
                if own || looks_like_id(key) {
                    match tool_kind_of(tool, key) {
                        Some(kind) => take_ids(key, kind, inner, ids),
                        None => {
                            ids.unknown.insert(key.clone());
                        }
                    }
                } else {
                    walk(tool, inner, ids);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| walk(tool, item, ids)),
        _ => {}
    }
}

fn take_ids(key: &str, kind: IdKind, value: &Value, ids: &mut Ids) {
    let values: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        Value::Null => Vec::new(),
        other => vec![other],
    };
    for value in values {
        match value.as_str().and_then(|s| Uuid::parse_str(s).ok()) {
            Some(id) => {
                ids.known.insert((kind, id));
            }
            None => {
                ids.unknown.insert(key.to_owned());
            }
        }
    }
}

/// Why a call may not run. The words go to the assistant as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// An id the assistant sent leads outside the grant, or nowhere.
    OutsideGrant {
        sent: String,
    },
    /// The world's Game Master has not allowed this connection here.
    NotAllowedHere,
    /// The world's Game Master has not allowed assistants to write here.
    WritingNotAllowed,
    /// A character connection may write only its own character.
    NotThisCharacter,
    UnknownArgument {
        name: String,
    },
}

impl Refused {
    pub fn message(&self) -> String {
        match self {
            Refused::OutsideGrant { sent } => {
                format!("refused: {sent} is not one of this connection's worlds")
            }
            Refused::NotAllowedHere => {
                "refused: this world's Game Master has not allowed assistants like this one here"
                    .to_owned()
            }
            Refused::WritingNotAllowed => {
                "refused: this world's Game Master has not allowed assistants to write here"
                    .to_owned()
            }
            Refused::NotThisCharacter => {
                "refused: this connection may change only its own character".to_owned()
            }
            Refused::UnknownArgument { name } => {
                format!("refused: `{name}` is not an argument assistants may use")
            }
        }
    }
}

/// One world a call reaches, with what decides it.
#[derive(Debug, Clone)]
pub struct Reached {
    pub world_id: Uuid,
    /// The id the assistant sent that led here, for the refusal's words.
    pub sent: String,
    pub capabilities: WorldCapabilities,
    /// Whether the person runs this world (Owner or Game Master).
    pub runs_world: bool,
}

/// The decision, given what the database said.
pub fn decide(
    grant: &McpGrant,
    writes: Option<&str>,
    ids: &Ids,
    unresolved: Option<&str>,
    reached: &[Reached],
) -> Result<(), Refused> {
    if let Some(name) = ids.unknown.iter().next() {
        return Err(Refused::UnknownArgument { name: name.clone() });
    }
    if let Some(sent) = unresolved {
        return Err(Refused::OutsideGrant {
            sent: sent.to_owned(),
        });
    }
    let actors: BTreeSet<Uuid> = ids
        .known
        .iter()
        .filter(|(kind, _)| *kind == IdKind::Actor)
        .map(|(_, id)| *id)
        .collect();
    for world in reached {
        let Some(granted) = grant.world(world.world_id) else {
            return Err(Refused::OutsideGrant {
                sent: world.sent.clone(),
            });
        };
        let caps = world.capabilities;
        match (granted.perspective, world.runs_world) {
            (Perspective::GameMaster, true) => {
                if !caps.game_masters_connect {
                    return Err(Refused::NotAllowedHere);
                }
            }
            // Granted as Game Master, but no longer runs the world: what a
            // demotion leaves is not a Game Master's connection.
            (Perspective::GameMaster, false) => return Err(Refused::NotAllowedHere),
            (Perspective::Character, runs) => {
                let may_connect = if runs {
                    caps.game_masters_connect
                } else {
                    caps.players_connect
                };
                if !may_connect {
                    return Err(Refused::NotAllowedHere);
                }
                if let Some(kind) = writes {
                    let may_write = if runs {
                        caps.gm_character_write
                    } else {
                        caps.players_write
                    };
                    if !may_write {
                        return Err(Refused::WritingNotAllowed);
                    }
                    // A Game Master's character connection writes as the
                    // Game Master, so it is held to its one character here
                    // (research R6). A player's writes are bounded by what
                    // the player may do, which the resolvers already check.
                    // Only a write of an actor, naming that character and
                    // no other: a lore entry, an item, a new actor or an
                    // NPC is the Game Master's, not the character's.
                    let writes_actor = kind == "actor" || kind.starts_with("actor:");
                    if runs
                        && (!writes_actor
                            || actors.is_empty()
                            || actors.iter().any(|a| Some(*a) != granted.actor_id))
                    {
                        return Err(Refused::NotThisCharacter);
                    }
                }
            }
        }
    }
    Ok(())
}

/// The world an id belongs to, or `None` if it leads nowhere.
pub fn world_of(conn: &mut PgConnection, kind: IdKind, id: Uuid) -> QueryResult<Option<Uuid>> {
    Ok(match kind {
        IdKind::World => Some(id),
        IdKind::AccountScoped => None,
        IdKind::Scene => scenes::table
            .find(id)
            .select(scenes::world_id)
            .first(conn)
            .optional()?,
        IdKind::Actor => world_actors::table
            .find(id)
            .select(world_actors::world_id)
            .first(conn)
            .optional()?,
        IdKind::LoreEntry => world_lore_entries::table
            .find(id)
            .select(world_lore_entries::world_id)
            .first(conn)
            .optional()?,
        IdKind::Item => world_items::table
            .find(id)
            .select(world_items::world_id)
            .first(conn)
            .optional()?,
        IdKind::Ability => world_abilities::table
            .find(id)
            .select(world_abilities::world_id)
            .first(conn)
            .optional()?,
        IdKind::Objective => world_objectives::table
            .find(id)
            .select(world_objectives::world_id)
            .first(conn)
            .optional()?,
        IdKind::Task => world_objective_tasks::table
            .inner_join(world_objectives::table)
            .filter(world_objective_tasks::id.eq(id))
            .select(world_objectives::world_id)
            .first(conn)
            .optional()?,
        IdKind::LoreRevision => world_lore_revisions::table
            .inner_join(
                world_lore_entries::table
                    .on(world_lore_entries::id.eq(world_lore_revisions::lore_entry_id)),
            )
            .filter(world_lore_revisions::id.eq(id))
            .select(world_lore_entries::world_id)
            .first(conn)
            .optional()?,
        // Explicit: entries point back at their cover and lead images, so
        // diesel generates no joinable between the two tables.
        IdKind::LoreImage => crate::schema::world_lore_image_assets::table
            .inner_join(world_lore_entries::table.on(
                world_lore_entries::id.eq(crate::schema::world_lore_image_assets::lore_entry_id),
            ))
            .filter(crate::schema::world_lore_image_assets::id.eq(id))
            .select(world_lore_entries::world_id)
            .first(conn)
            .optional()?,
        IdKind::SessionRecap => crate::schema::world_session_recaps::table
            .filter(crate::schema::world_session_recaps::id.eq(id))
            .select(crate::schema::world_session_recaps::world_id)
            .first(conn)
            .optional()?,
        IdKind::LoreAlias => crate::schema::world_lore_aliases::table
            .filter(crate::schema::world_lore_aliases::id.eq(id))
            .select(crate::schema::world_lore_aliases::world_id)
            .first(conn)
            .optional()?,
        IdKind::LoreKind => crate::schema::world_lore_kinds::table
            .filter(crate::schema::world_lore_kinds::id.eq(id))
            .select(crate::schema::world_lore_kinds::world_id)
            .first(conn)
            .optional()?,
        IdKind::ItemEffect => world_item_effects::table
            .inner_join(world_items::table)
            .filter(world_item_effects::id.eq(id))
            .select(world_items::world_id)
            .first(conn)
            .optional()?,
        IdKind::PlannedReward => world_objective_rewards::table
            .find(id)
            .select(world_objective_rewards::world_id)
            .first(conn)
            .optional()?,
        IdKind::ActorAbility => world_actor_abilities::table
            .inner_join(world_actors::table)
            .filter(world_actor_abilities::id.eq(id))
            .select(world_actors::world_id)
            .first(conn)
            .optional()?,
        IdKind::InventoryEntry => world_actor_inventory::table
            .inner_join(world_actors::table)
            .filter(world_actor_inventory::id.eq(id))
            .select(world_actors::world_id)
            .first(conn)
            .optional()?,
        IdKind::AbilityEffect => world_ability_effects::table
            .inner_join(world_abilities::table)
            .filter(world_ability_effects::id.eq(id))
            .select(world_abilities::world_id)
            .first(conn)
            .optional()?,
    })
}

/// Resolves every world-scoped id to its world: the worlds reached, keyed
/// by world, each with the first id that led there; or the first id that
/// leads nowhere (which reads, to the assistant, as outside the grant).
pub fn resolve(
    conn: &mut PgConnection,
    ids: &Ids,
) -> QueryResult<Result<BTreeMap<Uuid, String>, String>> {
    let mut worlds = BTreeMap::new();
    for (kind, id) in &ids.known {
        if *kind == IdKind::AccountScoped {
            continue;
        }
        match world_of(conn, *kind, *id)? {
            Some(world) => {
                worlds.entry(world).or_insert_with(|| id.to_string());
            }
            None => return Ok(Err(id.to_string())),
        }
    }
    Ok(Ok(worlds))
}

#[cfg(test)]
#[path = "reach_tests.rs"]
mod tests;
