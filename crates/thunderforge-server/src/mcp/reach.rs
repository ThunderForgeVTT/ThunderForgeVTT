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

use serde_json::Value;
use uuid::Uuid;

use super::grant::{McpGrant, Perspective, WorldCapabilities};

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
    /// Spec 111: an image uploaded to a scene.
    SceneImage,
    /// Spec 108: a world's own kind of lore entry.
    LoreKind,
    /// Spec 108: another name an entry answers to.
    LoreAlias,
    /// Spec 113: a relationship between two entries.
    LoreRelationship,
    /// Spec 113: a world's own relationship type.
    LoreRelationshipType,
    /// Spec 108: a session's recap.
    SessionRecap,
    ItemEffect,
    AbilityEffect,
    PlannedReward,
    InventoryEntry,
    /// An ability attached to an actor.
    ActorAbility,
    /// Spec 112: a picture job.
    ImageJob,
    /// Spec 118: a D&D Beyond import job.
    DndBeyondJob,
    /// Spec 124 US5: an accepted generated picture, to report. Anyone's:
    /// reach finds its world; the resolver checks the person sees it.
    GeneratedPicture,
    /// Spec 112: `generateImage`'s target, a lore entry, actor, world or
    /// scene by its id. Reach finds its world; the resolver checks it is the
    /// kind named.
    ImageTarget,
    /// Spec 121 US7: a piece a player brought in, waiting on the Game
    /// Master (spec 048).
    StagedContent,
    /// A sheet import or rollback on an actor (spec 048), named by
    /// `rollBackActor`'s `toImportId`. Its world is its actor's.
    ActorImport,
    /// Spec 125: a share of a connection with a world. Members see shares
    /// exist, so it reaches its world; the resolver checks who may change
    /// it.
    ConnectionShare,
    /// Spec 125: a request through a share, awaiting its sharer's decision.
    /// Personal: it reaches only for the share's sharer.
    SharedRequest,
    /// Spec 125: one of the caller's own connections (`shareConnection`).
    /// Account-scoped: the resolver checks ownership and records a miss.
    OwnConnection,
    /// Spec 129: a view of a location, and an approved picture of a sheet
    /// or view. Both reach only for whoever may change what they show
    /// ([`own_world_of`]): to anyone else they read as an id that leads
    /// nowhere (FR-020, FR-021).
    PlaceView,
    PictureReference,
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
    // Spec 123: `postRecapToDiscord`'s recap.
    ("recapId", IdKind::SessionRecap),
    // Spec 108: `linkLoreMention`'s two entries.
    ("sourceEntryId", IdKind::LoreEntry),
    ("targetEntryId", IdKind::LoreEntry),
    // Spec 113: proposals accepted or rejected, relationships and types.
    ("acceptTargetId", IdKind::LoreEntry),
    ("rejectTargetId", IdKind::LoreEntry),
    ("relationshipId", IdKind::LoreRelationship),
    ("typeId", IdKind::LoreRelationshipType),
    ("fromTypeId", IdKind::LoreRelationshipType),
    ("placeLoreEntryId", IdKind::LoreEntry),
    ("entryId", IdKind::LoreEntry),
    // Spec 111: `removeLoreImage`'s image.
    ("loreImageId", IdKind::LoreImage),
    ("itemId", IdKind::Item),
    ("abilityId", IdKind::Ability),
    ("objectiveId", IdKind::Objective),
    ("taskId", IdKind::Task),
    ("inventoryEntryId", IdKind::InventoryEntry),
    // Spec 112: a picture job.
    ("jobId", IdKind::ImageJob),
    // Spec 124 US5: a picture to report.
    ("pictureId", IdKind::GeneratedPicture),
    ("collectionId", IdKind::AccountScoped),
    ("compendiumId", IdKind::AccountScoped),
    // Spec 125: a share, a request through one, and one's own connection.
    ("shareId", IdKind::ConnectionShare),
    ("sharedRequestId", IdKind::SharedRequest),
    ("connectionId", IdKind::OwnConnection),
    // Spec 129: a location's view, and one approved picture.
    ("viewId", IdKind::PlaceView),
    ("versionId", IdKind::PictureReference),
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
    ("imageGenerationJob", IdKind::ImageJob),
    // Spec 121 US7: the staged piece the Game Master asked to adopt.
    ("adoptStagedContent", IdKind::StagedContent),
    ("updatePlaceView", IdKind::PlaceView),
    ("removePlaceView", IdKind::PlaceView),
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
    // Spec 111: a background is one of the scene's world's images.
    ("setSceneBackground", "assetId", IdKind::SceneImage),
    ("updateItemEffect", "effectId", IdKind::ItemEffect),
    ("updateAbilityEffect", "effectId", IdKind::AbilityEffect),
    ("reorderObjectives", "ids", IdKind::Objective),
    ("reorderObjectiveTasks", "ids", IdKind::Task),
    ("reorderPlaceViews", "ids", IdKind::PlaceView),
    // A multiattack names abilities (of the same world, the resolver says).
    ("setItemAttack", "multiattack", IdKind::Ability),
    ("setAbilityAttack", "multiattack", IdKind::Ability),
    ("removeItemEffect", "effectId", IdKind::ItemEffect),
    ("removeAbilityEffect", "effectId", IdKind::AbilityEffect),
    // Spec 126: a damage effect's type.
    ("setItemEffectDamageType", "effectId", IdKind::ItemEffect),
    (
        "setAbilityEffectDamageType",
        "effectId",
        IdKind::AbilityEffect,
    ),
    ("detachAbilityFromActor", "entryId", IdKind::ActorAbility),
    // Spec 112: `input.target.id`.
    ("generateImage", "id", IdKind::ImageTarget),
    // Spec 129: `target.id`, what the suggested references are for.
    ("imageGenerationStatus", "id", IdKind::ImageTarget),
    // Spec 118: a `jobId` is a D&D Beyond import to these, not a picture.
    ("dndBeyondImportJob", "jobId", IdKind::DndBeyondJob),
    ("dndBeyondImportReview", "jobId", IdKind::DndBeyondJob),
    ("dndBeyondImportPlan", "jobId", IdKind::DndBeyondJob),
    ("acceptDndBeyondImport", "jobId", IdKind::DndBeyondJob),
    ("cancelDndBeyondImport", "jobId", IdKind::DndBeyondJob),
    // Spec 119 T090: a filter on the queue of the world `worldId` reaches.
    // It names a person, and `decide::list` keeps a Player to their own.
    ("stagedContent", "playerId", IdKind::AccountScoped),
    // Spec 121 US7: whose pieces, in the world `worldId` reaches;
    // `decide::adopt_all` takes only that world's pending ones.
    ("adoptAllStagedContent", "playerId", IdKind::AccountScoped),
    // The import to roll back to. Reach finds its actor's world; the
    // resolver refuses an import that is not the named actor's.
    ("rollBackActor", "toImportId", IdKind::ActorImport),
];

/// Spec 121 US7: tools only the world's Game Master's own assistant may
/// use, whatever the scope and the capabilities would allow. Adopting is
/// the Game Master's decision (spec 048 FR-033b), and so is rolling a
/// character back to before an import (FR-044b); a Trusted Player may
/// adopt in the app, but not through an assistant, and a Game Master's
/// character connection is a player's view, not the Game Master's.
pub const GAME_MASTER_ONLY: &[&str] = &[
    "adoptStagedContent",
    "adoptAllStagedContent",
    "rollBackActor",
    // Spec 123: a world's Discord registration is its Game Master's alone.
    "worldDiscordConnection",
    "registerDiscordServer",
    "unregisterDiscordServer",
    // Spec 123 (research D7, D9): sessions and what a Discord channel hears.
    "startWorldSession",
    "endWorldSession",
    "setDiscordPostChoices",
    "postRecapToDiscord",
    // Spec 123 US5: what a lost Discord role does to a member.
    "setDiscordRoleLossChoice",
    // Spec 125 (research D13): whether members share generators with the
    // world, and stopping a member's share.
    "setWorldConnectionSharing",
    "stopWorldConnectionShare",
];

/// What a [`GAME_MASTER_ONLY`] tool does, in its refusal's words.
fn game_master_only_doing(tool: &str) -> &'static str {
    match tool {
        "rollBackActor" => "roll a character back",
        "worldDiscordConnection" => "see a world's Discord server",
        "registerDiscordServer" => "register a world in a Discord server",
        "unregisterDiscordServer" => "unregister a world from its Discord server",
        "startWorldSession" => "start a session",
        "endWorldSession" => "end a session",
        "setDiscordPostChoices" => "choose what a Discord channel hears",
        "postRecapToDiscord" => "post a recap to Discord",
        "setDiscordRoleLossChoice" => "choose what a lost Discord role does",
        "setWorldConnectionSharing" => "decide whether members share generators with a world",
        "stopWorldConnectionShare" => "stop a member's generator being shared with a world",
        _ => "adopt staged content",
    }
}

/// [`GAME_MASTER_ONLY`] held: every world the call reaches is granted to
/// this connection as its Game Master, and there is at least one.
pub fn game_master_only(grant: &McpGrant, tool: &str, reached: &[Reached]) -> Result<(), Refused> {
    if !GAME_MASTER_ONLY.contains(&tool) {
        return Ok(());
    }
    let as_game_master = !reached.is_empty()
        && reached.iter().all(|world| {
            world.runs_world
                && grant
                    .world(world.world_id)
                    .is_some_and(|w| w.perspective == Perspective::GameMaster)
        });
    if as_game_master {
        Ok(())
    } else {
        Err(Refused::GameMasterOnly {
            doing: game_master_only_doing(tool),
        })
    }
}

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
    // Spec 113: `applyLoreLinkProposals`' same check, per entry.
    "expectedRevisionId",
    // Spec 117: `editLoreEntry`'s same check.
    "baseRevisionId",
    // A game system's name (`dnd5e`), checked against the world's own.
    "gameSystemId",
    // Spec 123: Discord snowflakes, a server and a channel outside
    // ThunderForge. They reach no world; the registration's own checks
    // (the companion's report, the channel's owner) decide.
    "guildId",
    "channelId",
];

/// Spec 117 (research R3): ids a read confines to the `worldId` it is also
/// given, in its own SQL. They do not reach on their own, so a hidden, a
/// deleted, another world's and a made-up id are all answered the same way
/// by the resolver (no entry), and one bad id does not refuse a batch.
pub const TOOL_NOT_REACHING: &[(&str, &str)] = &[
    ("loreEntryById", "id"),
    ("loreEntryIndex", "parentId"),
    ("loreEntriesByIds", "ids"),
    ("loreRevisionDiff", "fromRevisionId"),
    ("loreRevisionDiff", "toRevisionId"),
    ("loreEntrySection", "loreEntryId"),
    // Spec 118: the member is looked up `WHERE id = $1 AND world_id = $2`,
    // the world the Game Master check already reached.
    ("setPlayerCharacterBinding", "worldMemberId"),
    // Spec 126: a "needs a ruling" mark is keyed by the `worldId` it is
    // given, and the entry's id is only its label there (an ability, an
    // item, a compendium entry or a condition): nothing is looked up or
    // written anywhere else. As a lore entry, every real one was refused.
    ("setRulesMark", "entryId"),
    ("clearRulesMark", "entryId"),
];

/// Whether `key` is confined to its world by `tool`'s resolver.
pub fn confined(tool: &str, key: &str) -> bool {
    TOOL_NOT_REACHING
        .iter()
        .any(|(t, k)| *t == tool && *k == key)
}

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
                if NOT_REACHING.contains(&key.as_str()) || confined(tool, key) {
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
    /// Spec 121 US7: a [`GAME_MASTER_ONLY`] tool, from any other connection.
    GameMasterOnly {
        doing: &'static str,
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
            Refused::GameMasterOnly { doing } => {
                format!("refused: only the world's Game Master's own assistant may {doing}")
            }
        }
    }
}

/// What a picture tool writes, for [`decide`] (spec 112). A picture's
/// target is not an actor argument, so the one-character rule for a Game
/// Master's character connection is held by
/// `image_generation::admission::character_bound` instead.
pub const PICTURE_WRITES: &str = "picture";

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
                        && kind != PICTURE_WRITES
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
pub async fn world_of(
    conn: &mut sqlx::PgConnection,
    kind: IdKind,
    id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    Ok(match kind {
        IdKind::World => Some(id),
        IdKind::AccountScoped => None,
        IdKind::OwnConnection => None,
        IdKind::ConnectionShare => {
            sqlx::query_scalar!("SELECT world_id FROM connection_shares WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::SharedRequest => {
            sqlx::query_scalar!("SELECT world_id FROM shared_requests WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::Scene => {
            sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::Actor => {
            sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::LoreEntry => {
            sqlx::query_scalar!("SELECT world_id FROM world_lore_entries WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::Item => {
            sqlx::query_scalar!("SELECT world_id FROM world_items WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::Ability => {
            sqlx::query_scalar!("SELECT world_id FROM world_abilities WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::Objective => {
            sqlx::query_scalar!("SELECT world_id FROM world_objectives WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::Task => {
            sqlx::query_scalar!("SELECT o.world_id FROM world_objective_tasks t JOIN world_objectives o ON o.id = t.objective_id WHERE t.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::LoreRevision => {
            sqlx::query_scalar!("SELECT e.world_id FROM world_lore_revisions r JOIN world_lore_entries e ON e.id = r.lore_entry_id WHERE r.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::ImageJob => {
            sqlx::query_scalar!(
                "SELECT world_id FROM image_generation_jobs WHERE id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::GeneratedPicture => {
            sqlx::query_scalar!(
                "SELECT world_id FROM image_generation_jobs WHERE id = $1 AND state = 'accepted'",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::StagedContent => {
            sqlx::query_scalar!(
                "SELECT world_id FROM world_staged_content WHERE id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::ActorImport => {
            sqlx::query_scalar!(
                "SELECT a.world_id FROM actor_imports i JOIN world_actors a ON a.id = i.actor_id WHERE i.id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::DndBeyondJob => {
            sqlx::query_scalar!(
                "SELECT world_id FROM dndbeyond_import_jobs WHERE id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::ImageTarget => sqlx::query_scalar!(
            r#"SELECT COALESCE(
                 (SELECT world_id FROM world_actors WHERE id = $1),
                 (SELECT world_id FROM world_lore_entries WHERE id = $1),
                 (SELECT world_id FROM scenes WHERE scene_id = $1),
                 (SELECT id FROM worlds WHERE id = $1)) AS "world""#,
            id
        )
        .fetch_one(&mut *conn)
        .await?,
        IdKind::PlaceView => {
            sqlx::query_scalar!("SELECT e.world_id FROM lore_place_views v JOIN world_lore_entries e ON e.id = v.lore_entry_id WHERE v.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::PictureReference => {
            sqlx::query_scalar!(
                "SELECT world_id FROM picture_reference_versions WHERE id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::LoreImage => {
            sqlx::query_scalar!("SELECT e.world_id FROM world_lore_image_assets i JOIN world_lore_entries e ON e.id = i.lore_entry_id WHERE i.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::SceneImage => {
            sqlx::query_scalar!(
                "SELECT world_id FROM canvas_image_assets WHERE asset_id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::SessionRecap => {
            sqlx::query_scalar!("SELECT world_id FROM world_session_recaps WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::LoreAlias => {
            sqlx::query_scalar!("SELECT world_id FROM world_lore_aliases WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::LoreKind => {
            sqlx::query_scalar!("SELECT world_id FROM world_lore_kinds WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::LoreRelationship => {
            sqlx::query_scalar!("SELECT world_id FROM world_lore_relationships WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::LoreRelationshipType => {
            sqlx::query_scalar!(
                "SELECT world_id FROM world_lore_relationship_types WHERE id = $1",
                id
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::ItemEffect => {
            sqlx::query_scalar!("SELECT i.world_id FROM world_item_effects f JOIN world_items i ON i.id = f.item_id WHERE f.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::PlannedReward => {
            sqlx::query_scalar!("SELECT world_id FROM world_objective_rewards WHERE id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::ActorAbility => {
            sqlx::query_scalar!("SELECT a.world_id FROM world_actor_abilities x JOIN world_actors a ON a.id = x.actor_id WHERE x.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::InventoryEntry => {
            sqlx::query_scalar!("SELECT a.world_id FROM world_actor_inventory x JOIN world_actors a ON a.id = x.actor_id WHERE x.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
        IdKind::AbilityEffect => {
            sqlx::query_scalar!("SELECT b.world_id FROM world_ability_effects f JOIN world_abilities b ON b.id = f.ability_id WHERE f.id = $1", id)
                .fetch_optional(&mut *conn)
                .await?
        }
    })
}

/// Spec 124 (R4): the kinds that belong to one person, not to a world. An id
/// of these reaches only among the caller's own, so another person's reads,
/// word for word, as an id that leads nowhere.
pub fn is_personal(kind: IdKind) -> bool {
    matches!(
        kind,
        IdKind::ImageJob | IdKind::DndBeyondJob | IdKind::SharedRequest
    )
}

/// The world of one of `caller`'s own jobs, or `None` for anyone else's.
pub async fn own_world_of(
    conn: &mut sqlx::PgConnection,
    caller: Uuid,
    kind: IdKind,
    id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    Ok(match kind {
        IdKind::ImageJob => {
            sqlx::query_scalar!(
                "SELECT world_id FROM image_generation_jobs WHERE id = $1 AND requested_by = $2",
                id,
                caller
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::DndBeyondJob => {
            sqlx::query_scalar!(
                "SELECT world_id FROM dndbeyond_import_jobs WHERE id = $1 AND user_id = $2",
                id,
                caller
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        // Spec 125: a request awaiting a decision is its sharer's.
        IdKind::SharedRequest => {
            sqlx::query_scalar!(
                "SELECT r.world_id FROM shared_requests r
                 JOIN connection_shares s ON s.id = r.share_id
                 WHERE r.id = $1 AND s.sharer_id = $2",
                id,
                caller
            )
            .fetch_optional(&mut *conn)
            .await?
        }
        IdKind::PlaceView | IdKind::PictureReference => {
            if crate::picture_references::may_reach(conn, caller, id).await? {
                world_of(conn, kind, id).await?
            } else {
                None
            }
        }
        // Spec 129: `generateImage` also names a view, as what to draw or
        // as a reference.
        IdKind::ImageTarget => match world_of(conn, kind, id).await? {
            Some(world) => Some(world),
            None if crate::picture_references::may_reach(conn, caller, id).await? => {
                world_of(conn, IdKind::PlaceView, id).await?
            }
            None => None,
        },
        other => world_of(conn, other, id).await?,
    })
}

/// Resolves every world-scoped id to its world: the worlds reached, keyed
/// by world, each with the first id that led there; or the first id that
/// leads nowhere (which reads, to the assistant, as outside the grant). A
/// personal id ([`is_personal`]) leads somewhere only when it is `caller`'s.
pub async fn resolve(
    conn: &mut sqlx::PgConnection,
    caller: Uuid,
    ids: &Ids,
) -> Result<Result<BTreeMap<Uuid, String>, String>, sqlx::Error> {
    let mut worlds = BTreeMap::new();
    for (kind, id) in &ids.known {
        if matches!(kind, IdKind::AccountScoped | IdKind::OwnConnection) {
            continue;
        }
        match own_world_of(conn, caller, *kind, *id).await? {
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
