//! Rows of spec 107's tables, as the assistant code reads them.

use chrono::{DateTime, Utc};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AssistantClient {
    pub id: Uuid,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<Option<String>>,
    pub registration: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct AssistantConnection {
    pub id: Uuid,
    pub user_id: Uuid,
    pub client_id: Uuid,
    pub client_name: String,
    pub scopes: Vec<Option<String>>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_reason: Option<String>,
    pub created_by: Uuid,
    pub updated_by: Uuid,
}

#[derive(Debug, Clone)]
pub struct AssistantConnectionWorld {
    pub connection_id: Uuid,
    pub world_id: Uuid,
    pub perspective: String,
    pub actor_id: Option<Uuid>,
}

/// Postgres arrays may hold nulls; none of ours should, so nulls drop.
pub fn strings(values: Vec<Option<String>>) -> Vec<String> {
    values.into_iter().flatten().collect()
}

/// The AI-assisted tag on one piece of content (US2).
#[derive(Debug, Clone)]
pub struct ContentAiProvenance {
    pub kind: String,
    pub content_id: Uuid,
    pub world_id: Option<Uuid>,
    pub client_name: String,
    pub assisted_for: Option<Uuid>,
    pub last_client_name: String,
    pub edited_by: Vec<Option<Uuid>>,
    pub first_at: DateTime<Utc>,
    pub last_assisted_at: DateTime<Utc>,
    pub last_human_edit_at: Option<DateTime<Utc>>,
}
