//! `aiAssisted` on content (spec 107 US2, contracts/graphql.md): the tag as
//! the content's readers see it. No new visibility rule: whoever may see the
//! content sees its tag.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use async_graphql::dataloader::{DataLoader, Loader};
use async_graphql::{Context, SimpleObject};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use super::provenance::{Kind, load};
use crate::graphql::mutations_sheet_import::GraphQLUserSummary;
use crate::schema::users;
use crate::state::AppState;

/// Written through an assistant connection.
#[derive(SimpleObject, Debug, Clone)]
pub struct AiAssistedTag {
    /// The client that first wrote it, as it named itself.
    pub client: String,
    /// The latest client, when another has written since.
    pub last_client: Option<String>,
    /// Whom it was written for; null once that account is gone.
    pub assisted_for: Option<GraphQLUserSummary>,
    /// People who edited it afterwards, oldest first.
    pub edited_by: Vec<GraphQLUserSummary>,
    pub first_at: DateTime<Utc>,
}

/// Batches the tags a response asks for. No cache: a tag can change between
/// requests.
pub struct AiTagLoader {
    pub state: AppState,
}

impl Loader<(Kind, Uuid)> for AiTagLoader {
    type Value = AiAssistedTag;
    type Error = Arc<String>;

    async fn load(
        &self,
        keys: &[(Kind, Uuid)],
    ) -> Result<HashMap<(Kind, Uuid), AiAssistedTag>, Self::Error> {
        let mut conn = self
            .state
            .db_pool
            .get()
            .map_err(|_| Arc::new("Failed to get DB connection".to_owned()))?;
        let keys = keys.to_vec();
        tokio::task::spawn_blocking(move || tags(&mut conn, &keys))
            .await
            .map_err(|_| Arc::new("Failed to spawn blocking task".to_owned()))?
            .map_err(|e| Arc::new(e.to_string()))
    }
}

pub(crate) fn tags(
    conn: &mut PgConnection,
    keys: &[(Kind, Uuid)],
) -> QueryResult<HashMap<(Kind, Uuid), AiAssistedTag>> {
    let mut by_kind: HashMap<Kind, Vec<Uuid>> = HashMap::new();
    for (kind, id) in keys {
        by_kind.entry(*kind).or_default().push(*id);
    }
    let mut rows = Vec::new();
    for (kind, ids) in by_kind {
        rows.extend(load(conn, kind, &ids)?.into_values().map(|row| (kind, row)));
    }
    let people: HashSet<Uuid> = rows
        .iter()
        .flat_map(|(_, row)| {
            row.assisted_for
                .into_iter()
                .chain(row.edited_by.iter().flatten().copied())
        })
        .collect();
    let people = summaries(conn, &people.into_iter().collect::<Vec<_>>())?;
    Ok(rows
        .into_iter()
        .map(|(kind, row)| {
            let tag = AiAssistedTag {
                last_client: (row.last_client_name != row.client_name)
                    .then(|| row.last_client_name.clone()),
                client: row.client_name,
                assisted_for: row.assisted_for.and_then(|id| people.get(&id).cloned()),
                edited_by: row
                    .edited_by
                    .iter()
                    .flatten()
                    .filter_map(|id| people.get(id).cloned())
                    .collect(),
                first_at: row.first_at,
            };
            ((kind, row.content_id), tag)
        })
        .collect())
}

fn summaries(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> QueryResult<HashMap<Uuid, GraphQLUserSummary>> {
    let rows: Vec<(Uuid, String, Option<String>, Option<String>)> = users::table
        .filter(users::id.eq_any(ids))
        .select((
            users::id,
            users::username,
            users::first_name,
            users::last_name,
        ))
        .load(conn)?;
    Ok(rows
        .into_iter()
        .map(|(id, username, first, last)| {
            let full = [first, last]
                .into_iter()
                .flatten()
                .filter(|part| !part.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let display_name = if full.is_empty() {
                username.clone()
            } else {
                full
            };
            (
                id,
                GraphQLUserSummary {
                    id,
                    username,
                    display_name,
                },
            )
        })
        .collect())
}

/// The tag on one piece of content, batched with its siblings when the
/// schema carries a [`DataLoader`] (the app's does), loaded alone otherwise.
pub async fn ai_assisted(
    ctx: &Context<'_>,
    kind: Kind,
    id: Uuid,
) -> async_graphql::Result<Option<AiAssistedTag>> {
    if let Some(loader) = ctx.data_opt::<DataLoader<AiTagLoader>>() {
        return loader
            .load_one((kind, id))
            .await
            .map_err(|e| async_graphql::Error::new(e.to_string()));
    }
    let state = ctx.data::<AppState>()?.clone();
    AiTagLoader { state }
        .load(&[(kind, id)])
        .await
        .map(|mut found| found.remove(&(kind, id)))
        .map_err(|e| async_graphql::Error::new(e.to_string()))
}

/// The loader the app's schema carries.
pub fn loader(state: AppState) -> DataLoader<AiTagLoader> {
    DataLoader::new(AiTagLoader { state }, tokio::spawn)
}
