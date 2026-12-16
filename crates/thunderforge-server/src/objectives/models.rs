//! Rows of spec 106's tables.

use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Objective {
    pub id: Uuid,
    pub world_id: Uuid,
    pub title: String,
    pub body: String,
    pub giver_actor_id: Option<Uuid>,
    pub place_lore_entry_id: Option<Uuid>,
    pub place_scene_id: Option<Uuid>,
    pub status: String,
    pub status_changed_at: Option<DateTime<Utc>>,
    pub status_changed_by: Option<Uuid>,
    pub tags: Vec<Option<String>>,
    pub position: i32,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Objective {
    pub fn tag_list(&self) -> Vec<String> {
        self.tags.iter().flatten().cloned().collect()
    }
}

#[derive(Debug, Clone)]
pub struct ObjectiveTask {
    pub id: Uuid,
    pub objective_id: Uuid,
    pub title: String,
    pub body: String,
    pub optional: bool,
    pub hidden: bool,
    pub status: String,
    pub status_changed_at: Option<DateTime<Utc>>,
    pub status_changed_by: Option<Uuid>,
    pub position: i32,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct LogRow {
    pub id: Uuid,
    pub world_id: Uuid,
    pub world_event_id: Option<i64>,
    pub action: String,
    pub objective_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub objective_title: String,
    pub task_title: Option<String>,
    pub detail: Option<String>,
    pub actor_ids: Vec<Option<Uuid>>,
    pub to_party: bool,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub grant_id: Option<Uuid>,
}

impl LogRow {
    pub fn actors(&self) -> Vec<Uuid> {
        self.actor_ids.iter().flatten().copied().collect()
    }
}

#[derive(Debug, Clone)]
pub struct PlannedReward {
    pub id: Uuid,
    pub world_id: Uuid,
    pub objective_id: Uuid,
    pub task_id: Option<Uuid>,
    pub kind: String,
    pub item_id: Option<Uuid>,
    pub item_name: Option<String>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub known: bool,
    pub position: i32,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct Grant {
    pub id: Uuid,
    pub world_id: Uuid,
    pub objective_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub planned_reward_id: Option<Uuid>,
    pub objective_title: Option<String>,
    pub kind: String,
    pub item_id: Option<Uuid>,
    pub item_name: Option<String>,
    pub amount: Option<i32>,
    pub unit: Option<String>,
    pub unit_label: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub share: String,
    pub granted_by: Uuid,
    pub granted_at: DateTime<Utc>,
    pub revoked_by: Option<Uuid>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct Receipt {
    pub id: Uuid,
    pub grant_id: Uuid,
    pub actor_id: Uuid,
    pub actor_label: String,
    pub amount: i32,
    pub taken_back: i32,
    pub shortfall: i32,
    pub position: i32,
}

#[derive(Debug, Clone)]
pub struct Movement {
    pub id: Uuid,
    pub world_id: Uuid,
    pub actor_id: Uuid,
    pub item_id: Option<Uuid>,
    pub item_name: String,
    pub quantity: i32,
    pub reason: String,
    pub grant_id: Option<Uuid>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
}
