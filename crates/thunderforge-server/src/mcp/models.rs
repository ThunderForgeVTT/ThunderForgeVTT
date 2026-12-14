//! Rows of spec 107's tables, as Diesel reads and writes them.

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::schema::{
    assistant_calls, assistant_clients, assistant_connection_worlds, assistant_connections,
    assistant_tokens, content_ai_provenance, content_ai_writes, world_assistant_capabilities,
};

#[derive(Queryable, Selectable, Debug, Clone)]
#[diesel(table_name = assistant_clients)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct AssistantClient {
    pub id: Uuid,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<Option<String>>,
    pub registration: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Insertable, Debug)]
#[diesel(table_name = assistant_clients)]
pub struct NewAssistantClient<'a> {
    pub client_id: &'a str,
    pub client_name: &'a str,
    pub redirect_uris: Vec<Option<String>>,
    pub registration: &'a str,
}

#[derive(Queryable, Selectable, Debug, Clone)]
#[diesel(table_name = assistant_connections)]
#[diesel(check_for_backend(diesel::pg::Pg))]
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

#[derive(Insertable, Debug)]
#[diesel(table_name = assistant_connections)]
pub struct NewAssistantConnection<'a> {
    pub user_id: Uuid,
    pub client_id: Uuid,
    pub client_name: &'a str,
    pub scopes: Vec<Option<String>>,
    pub created_by: Uuid,
    pub updated_by: Uuid,
}

#[derive(Queryable, Selectable, Insertable, Debug, Clone)]
#[diesel(table_name = assistant_connection_worlds)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct AssistantConnectionWorld {
    pub connection_id: Uuid,
    pub world_id: Uuid,
    pub perspective: String,
    pub actor_id: Option<Uuid>,
}

#[derive(Queryable, Selectable, Debug, Clone)]
#[diesel(table_name = assistant_tokens)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct AssistantToken {
    pub token_hash: Vec<u8>,
    pub connection_id: Uuid,
    pub kind: String,
    pub expires_at: Option<DateTime<Utc>>,
    pub replaced_by: Option<Vec<u8>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Insertable, Debug)]
#[diesel(table_name = assistant_tokens)]
pub struct NewAssistantToken {
    pub token_hash: Vec<u8>,
    pub connection_id: Uuid,
    pub kind: &'static str,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Insertable, Debug)]
#[diesel(table_name = assistant_calls)]
pub struct NewAssistantCall<'a> {
    pub connection_id: Uuid,
    pub tool: &'a str,
    pub outcome: &'static str,
    pub duration_ms: i32,
    pub bytes_in: i32,
    pub bytes_out: i32,
}

#[derive(Queryable, Selectable, Debug, Clone)]
#[diesel(table_name = world_assistant_capabilities)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct WorldAssistantCapabilitiesRow {
    pub world_id: Uuid,
    pub players_connect: bool,
    pub players_write: bool,
    pub game_masters_connect: bool,
    pub gm_character_write: bool,
    pub created_at: DateTime<Utc>,
    pub updated_by: Uuid,
    pub updated_at: DateTime<Utc>,
}

/// Postgres arrays may hold nulls; none of ours should, so nulls drop.
pub fn strings(values: Vec<Option<String>>) -> Vec<String> {
    values.into_iter().flatten().collect()
}

/// The AI-assisted tag on one piece of content (US2).
#[derive(Queryable, Selectable, Debug, Clone)]
#[diesel(table_name = content_ai_provenance)]
#[diesel(check_for_backend(diesel::pg::Pg))]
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

#[derive(Insertable, Debug)]
#[diesel(table_name = content_ai_provenance)]
pub struct NewContentAiProvenance<'a> {
    pub kind: &'a str,
    pub content_id: Uuid,
    pub world_id: Option<Uuid>,
    pub client_name: &'a str,
    pub assisted_for: Option<Uuid>,
    pub last_client_name: &'a str,
}

/// One write an assistant made, appended and never changed.
#[derive(Insertable, Debug)]
#[diesel(table_name = content_ai_writes)]
pub struct NewContentAiWrite<'a> {
    pub kind: &'a str,
    pub content_id: Uuid,
    pub world_id: Option<Uuid>,
    pub connection_id: Option<Uuid>,
    pub user_id: Uuid,
    pub client_name: &'a str,
    pub tool: &'a str,
    pub bytes: i32,
    pub world_event_id: Option<i64>,
}
