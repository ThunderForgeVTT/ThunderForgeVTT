//! What a person made, in the export's own words.
//!
//! Spec 039 T076, ADR-011 as amended 2026-09-10.
//!
//! # Why this exists now
//!
//! A disabled account has thirty days to download its data (FR-031, FR-032),
//! and a download missing that person's characters, lore and items is not the
//! remedy the spec promises. The export's `scenes` and `actors` had been empty
//! placeholders since May 2026.
//!
//! # Shapes, not rows
//!
//! ADR-011 rejected raw table dumps because they leak internal schema and
//! bypass the contract's versioning, and that still holds. Each kind of content
//! is exported as a shape named in the export's vocabulary — what somebody
//! would recognise as their work — and the manifest's version moves to `v2`
//! with it. Internal bookkeeping (permission flags, claim state, storage keys
//! that mean nothing outside this instance) is left out.
//!
//! # What "theirs" means
//!
//! A character is theirs if they **own** it, in any world — which is how a
//! player's character comes along even though a Game Master created the world.
//! Items, abilities, lore and collections are theirs if they created them.
//! Scenes are theirs if they own them.

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// A character, whole: its sheet and everything it carries.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedActor {
    pub id: Uuid,
    pub world_id: Uuid,
    pub label: String,
    pub description: Option<String>,
    pub actor_type: String,
    pub game_system_id: Option<String>,
    pub is_npc: bool,
    /// Whether players see it, if it is an NPC (owner decision 2026-09-15).
    pub visible_to_players: bool,
    /// Spec 046 FR-016: a named individual, whose tokens place linked.
    pub is_unique: bool,
    /// Spec 132: its home town and faction in words, as far as the person
    /// exporting may read them.
    pub home_town: Option<String>,
    pub faction: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
    /// The sheet, as the game system stores it — the part of a character that
    /// is most obviously somebody's work.
    pub system_data: Option<ExportedSystemData>,
    /// Ability names, as the character knows them.
    pub abilities: Vec<String>,
    pub inventory: Vec<ExportedInventoryLine>,
    /// Image roles and the stored objects behind them. The bytes are not in
    /// the export (ADR-011: the ZIP packages JSON only).
    pub images: Vec<ExportedImage>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedSystemData {
    pub game_system_id: String,
    pub abilities: Option<serde_json::Value>,
    pub resources: Option<serde_json::Value>,
    pub proficiencies: Option<serde_json::Value>,
    pub traits: Option<serde_json::Value>,
    pub spells: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedInventoryLine {
    pub name: String,
    pub quantity: i32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedImage {
    pub role: String,
    pub asset_id: Uuid,
    /// Spec 044 FR-040: the hero spec that drew the image, when it was built
    /// rather than uploaded, so an exported look can be rebuilt.
    pub hero_spec: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedItem {
    pub id: Uuid,
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    /// What it is as an attack (spec 046).
    pub attack: ExportedAttack,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

/// What an ability or item is as an attack (spec 046 data-model.md): its
/// reach or ranges, whether it needs line of sight, and what it costs.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedAttack {
    pub reach: Option<f64>,
    pub range_normal: Option<f64>,
    pub range_long: Option<f64>,
    pub needs_line_of_sight: bool,
    pub action_cost: String,
    pub legendary_cost: i32,
    /// Ability ids, in the world the ability or item is in.
    pub multiattack: Vec<Uuid>,
    /// Spec 084: an item's pack properties (`two_handed`); none on an ability.
    pub properties: Vec<String>,
}

impl From<crate::combat::attack_fields::AttackFields> for ExportedAttack {
    fn from(f: crate::combat::attack_fields::AttackFields) -> Self {
        ExportedAttack {
            reach: f.reach,
            range_normal: f.range_normal,
            range_long: f.range_long,
            needs_line_of_sight: f.needs_line_of_sight,
            action_cost: f.action_cost,
            legendary_cost: f.legendary_cost,
            multiattack: f.multiattack,
            properties: f.properties,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedAbility {
    pub id: Uuid,
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub classification: String,
    pub grade: Option<i32>,
    /// What it is as an attack (spec 046).
    pub attack: ExportedAttack,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedLoreEntry {
    pub id: Uuid,
    pub world_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub title: String,
    pub slug: String,
    /// The Markdown source, which is what the person wrote.
    pub content: String,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedScene {
    pub id: Uuid,
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub kind: String,
    pub width: i32,
    pub height: i32,
    pub grid_size: i32,
    pub grid_type: String,
    pub summary_markdown: Option<String>,
    pub hidden: bool,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedCollection {
    pub id: Uuid,
    pub world_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub members: Vec<ExportedCollectionMember>,
    pub created_at: NaiveDateTime,
    pub updated_at: NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedCollectionMember {
    pub member_type: String,
    pub member_id: Uuid,
}

/// Something this person holds that the export deliberately does not carry,
/// and why (spec 049 FR-052, spec 050 FR-009c).
///
/// Named rather than left out, because a download that is silently thinner
/// than the shelf it came from reads as lost data. The reason is the one every
/// other route out gives, in the same words.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WithheldFromExport {
    /// What kind of thing was withheld — `compendium` today.
    pub kind: &'static str,
    pub id: Uuid,
    /// What the person calls it, so they can recognise what is missing.
    pub title: String,
    pub reason: &'static str,
}

/// Everything above, for one person.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ExportedContent {
    pub actors: Vec<ExportedActor>,
    pub items: Vec<ExportedItem>,
    pub abilities: Vec<ExportedAbility>,
    pub lore_entries: Vec<ExportedLoreEntry>,
    pub scenes: Vec<ExportedScene>,
    pub collections: Vec<ExportedCollection>,
    pub withheld: Vec<WithheldFromExport>,
    pub brought_characters: Vec<ExportedBroughtCharacter>,
    pub actor_imports: Vec<ExportedActorImport>,
    pub place_views: Vec<ExportedPlaceView>,
    pub reference_pictures: Vec<ExportedReferencePicture>,
}

/// A location's view the person described (spec 129).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedPlaceView {
    pub id: Uuid,
    pub world_id: Uuid,
    pub lore_entry_id: Uuid,
    pub name: String,
    pub words: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A picture the person approved for a character's sheet or a location's view
/// (spec 129), as facts, like every other picture in the export.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedReferencePicture {
    pub id: Uuid,
    pub world_id: Uuid,
    /// The character, for a sheet.
    pub actor_id: Option<Uuid>,
    /// The view, for a location.
    pub view_id: Option<Uuid>,
    pub version: i32,
    pub subject: Option<String>,
    /// What the sheet says the character is now (spec 131).
    pub depicted_as: Option<String>,
    pub depicted_words: Option<String>,
    pub words: Option<String>,
    pub width: i32,
    pub height: i32,
    pub byte_size: i32,
    pub created_at: DateTime<Utc>,
}

/// A character the person brought in from a sheet (spec 048 T083), with
/// every version: the file's facts and the server's reading of it. The file
/// itself is in the ZIP at `file`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedBroughtCharacter {
    pub id: Uuid,
    pub system_id: String,
    pub name: String,
    pub created_at: NaiveDateTime,
    pub versions: Vec<ExportedSheetVersion>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedSheetVersion {
    pub id: Uuid,
    pub version_no: i32,
    /// Where the ZIP keeps the file: `sheets/{character}/v{n}.pdf`.
    pub file: String,
    pub file_sha256: String,
    pub file_bytes: i32,
    pub file_pages: i16,
    pub reader_id: String,
    pub reader_version: String,
    pub reading: serde_json::Value,
    pub corrections: serde_json::Value,
    pub created_at: NaiveDateTime,
}

/// One import onto, or rollback of, a character the person owns: what was
/// written, from which version, and when.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ExportedActorImport {
    pub id: Uuid,
    pub world_id: Uuid,
    pub actor_id: Uuid,
    /// `import` or `rollback`.
    pub kind: &'static str,
    /// The version applied; absent once its file is no longer kept.
    pub version_id: Option<Uuid>,
    pub restored_from: Option<Uuid>,
    pub written: serde_json::Value,
    pub applied_at: NaiveDateTime,
}

/// Where the ZIP keeps a version's file.
pub fn sheet_zip_path(character: Uuid, version_no: i32) -> String {
    format!("sheets/{character}/v{version_no}.pdf")
}

/// Each kept sheet the export lists, as its ZIP path and bytes (spec 048
/// T083). Read from storage by the keys the database holds for this person,
/// never by a path the export carries.
pub(super) async fn sheet_files_of(
    state: &crate::AppState,
    user_id: uuid::Uuid,
    export: &super::UserDataExport,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    if export.brought_characters.is_empty() {
        return Ok(Vec::new());
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;
    let keys = crate::sheet_import::storage::file_keys_of(&mut conn, user_id)
        .await
        .map_err(|_| "Failed to query sheet files".to_string())?;
    drop(conn);
    let cfg = crate::storage::rustfs::RustFsConfig::resolve(state).await;
    let mut files = Vec::with_capacity(keys.len());
    for (character, version_no, key) in keys {
        let bytes = crate::storage::rustfs::read_object(&cfg, &key)
            .await
            .map_err(|e| format!("Failed to read a kept sheet: {e}"))?;
        files.push((sheet_zip_path(character, version_no), bytes));
    }
    Ok(files)
}
