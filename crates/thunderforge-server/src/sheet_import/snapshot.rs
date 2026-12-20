//! An actor as an import finds it: what the plan diffs against, and the
//! before-snapshot a rollback restores (FR-040).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thunderforge_sheet_import::{ActorSnapshot, ContentTarget, CurrentLink, SheetMapping};
use uuid::Uuid;

use crate::models::WorldActor;

/// The data types an actor's system data has, one column each.
pub const DATA_TYPES: [&str; 5] = [
    "ability_data",
    "resource_data",
    "proficiency_data",
    "trait_data",
    "spell_data",
];

/// One ability the actor links: a world ability, or staged content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbilityLink {
    pub id: Uuid,
    pub ability_id: Option<Uuid>,
    pub staged_id: Option<Uuid>,
    pub name: String,
    pub prepared: Option<bool>,
    pub granted_by: Option<String>,
    pub uses_max: Option<i16>,
    pub uses_used: Option<i16>,
    pub recharge: Option<String>,
    /// The world ability's vocabulary type, or the staged piece's kind.
    pub vocabulary: Option<String>,
    /// What the character chose for the feature (spec 119 FR-002). A
    /// snapshot taken before choices existed has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    /// The character's own text and attack (spec 122). Absent in snapshots
    /// taken before them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack: Option<Value>,
}

/// One item the actor carries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryLink {
    pub id: Uuid,
    pub item_id: Option<Uuid>,
    pub staged_id: Option<Uuid>,
    pub name: String,
    pub quantity: i32,
    pub equipped: bool,
    pub attuned: bool,
    /// The character's own attack with the item (spec 122).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attack: Option<Value>,
}

/// A description as it was, `text: None` when there was none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Described {
    pub text: Option<String>,
}

/// Everything an import writes, as it is now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActorState {
    pub label: String,
    /// The actor's description (spec 118 FR-024: a placeholder's may be
    /// cleared by an import). Absent in snapshots taken before spec 118, and
    /// a rollback to one of those leaves the description alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Described>,
    /// Data type to its object; a type the actor has no data for is absent.
    pub system_data: BTreeMap<String, Value>,
    pub abilities: Vec<AbilityLink>,
    pub inventory: Vec<InventoryLink>,
}

/// The actor, its state, and whether a sheet was imported onto it before.
pub struct ActorContext {
    pub actor: WorldActor,
    pub state: ActorState,
    pub is_reimport: bool,
}

pub async fn load(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
) -> Result<ActorContext, sqlx::Error> {
    let actor = sqlx::query_as!(
        WorldActor,
        r#"SELECT id, world_id, scene_id, actor_type, game_system_id, label,
                  created_by, owned_by, is_public, is_npc, created_at, updated_at,
                  description, available_for_claim, is_unique, visible_to_players,
                  art_locked, origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_actors WHERE id = $1 LIMIT 1"#,
        actor_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    let columns = sqlx::query!(
        "SELECT ability_data, resource_data, proficiency_data, trait_data, spell_data
         FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
        actor_id,
    )
    .fetch_optional(&mut *conn)
    .await?;
    let mut system_data = BTreeMap::new();
    if let Some(row) = columns {
        let values = [
            row.ability_data,
            row.resource_data,
            row.proficiency_data,
            row.trait_data,
            row.spell_data,
        ];
        for (name, value) in DATA_TYPES.iter().zip(values) {
            if let Some(value) = value {
                system_data.insert(name.to_string(), value);
            }
        }
    }

    let abilities = sqlx::query_as!(
        AbilityLink,
        r#"SELECT l.id, l.ability_id, l.staged_id, l.ability_name_snapshot AS name, l.prepared,
                  l.granted_by, l.uses_max, l.uses_used, l.recharge,
                  COALESCE(a.classification, s.kind) AS "vocabulary?", l.choice,
                  l.details, l.attack
           FROM world_actor_abilities AS l
           LEFT JOIN world_abilities AS a ON a.id = l.ability_id
           LEFT JOIN world_staged_content AS s ON s.id = l.staged_id
           WHERE l.actor_id = $1
           ORDER BY l.created_at ASC, l.id ASC"#,
        actor_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    let inventory = sqlx::query_as!(
        InventoryLink,
        "SELECT id, item_id, staged_id, item_name_snapshot AS name, quantity, equipped, attuned,
                attack
         FROM world_actor_inventory
         WHERE actor_id = $1
         ORDER BY created_at ASC, id ASC",
        actor_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    let is_reimport = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM actor_imports WHERE actor_id = $1 AND kind = $2
           ) AS "exists!""#,
        actor_id,
        super::ActorImportKind::Import as super::ActorImportKind,
    )
    .fetch_one(&mut *conn)
    .await?;

    Ok(ActorContext {
        state: ActorState {
            label: actor.label.clone(),
            description: Some(Described {
                text: actor.description.clone(),
            }),
            system_data,
            abilities,
            inventory,
        },
        actor,
        is_reimport,
    })
}

/// The neutral kind a stored link is, by the declaration: the kind whose
/// target is this vocabulary type, or the item kind.
fn neutral_kind(mapping: &SheetMapping, item: bool, vocabulary: Option<&str>) -> Option<String> {
    mapping
        .content
        .iter()
        .find(|(_, target)| match target {
            ContentTarget::Item => item,
            ContentTarget::Ability { vocabulary: v } => !item && Some(v.as_str()) == vocabulary,
            ContentTarget::Refine => false,
        })
        .map(|(kind, _)| kind.clone())
}

impl ActorContext {
    /// What the planner diffs against: each target's value, and the links.
    pub fn snapshot(&self, mapping: &SheetMapping) -> ActorSnapshot {
        let mut values = BTreeMap::new();
        values.insert(
            "actor.label".to_string(),
            Value::String(self.state.label.clone()),
        );
        for (data_type, object) in &self.state.system_data {
            for (key, value) in object.as_object().into_iter().flatten() {
                values.insert(format!("{data_type}.{key}"), value.clone());
            }
        }
        let mut links = Vec::new();
        for link in &self.state.abilities {
            let Some(kind) = neutral_kind(mapping, false, link.vocabulary.as_deref()) else {
                continue;
            };
            let Some(id) = link.ability_id.or(link.staged_id) else {
                continue;
            };
            links.push(CurrentLink {
                kind,
                name: link.name.clone(),
                id: id.to_string(),
                staged: link.staged_id.is_some(),
            });
        }
        if let Some(kind) = neutral_kind(mapping, true, None) {
            for link in &self.state.inventory {
                let Some(id) = link.item_id.or(link.staged_id) else {
                    continue;
                };
                links.push(CurrentLink {
                    kind: kind.clone(),
                    name: link.name.clone(),
                    id: id.to_string(),
                    staged: link.staged_id.is_some(),
                });
            }
        }
        ActorSnapshot {
            is_reimport: self.is_reimport,
            values,
            links,
        }
    }

    /// The system data as an object per type, empty where the actor has none.
    pub fn data_objects(&self) -> BTreeMap<String, Map<String, Value>> {
        DATA_TYPES
            .iter()
            .map(|data_type| {
                let object = self
                    .state
                    .system_data
                    .get(*data_type)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                (data_type.to_string(), object)
            })
            .collect()
    }
}
