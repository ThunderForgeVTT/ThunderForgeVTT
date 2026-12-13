//! Spec 106 US5: the activity log of a world's objectives, read for one
//! reader (research R5). The Game Master reads every step; a player reads
//! the steps of what they can see, and the grants and revocations their
//! characters received, never what was written or withdrawn.

use async_graphql::{Context, Enum, Result as GraphQLResult, SimpleObject};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use crate::graphql::app_state;
use crate::graphql::objectives::{db, member_view, with_conn};
use crate::graphql::objectives_types::View;
use crate::objectives::log::{Action, LogFilter, ReadRow, read_log};
use crate::schema::users;

#[derive(Enum, Clone, Copy, Debug, PartialEq, Eq)]
#[graphql(name = "ObjectiveLogAction")]
pub enum GraphQLLogAction {
    Written,
    Shown,
    Withdrawn,
    TaskCleared,
    TaskFailed,
    TaskReopened,
    Completed,
    Failed,
    Reopened,
    Granted,
    Revoked,
    Deleted,
}

impl From<Action> for GraphQLLogAction {
    fn from(action: Action) -> Self {
        match action {
            Action::Written => Self::Written,
            Action::Shown => Self::Shown,
            Action::Withdrawn => Self::Withdrawn,
            Action::TaskCleared => Self::TaskCleared,
            Action::TaskFailed => Self::TaskFailed,
            Action::TaskReopened => Self::TaskReopened,
            Action::Completed => Self::Completed,
            Action::Failed => Self::Failed,
            Action::Reopened => Self::Reopened,
            Action::Granted => Self::Granted,
            Action::Revoked => Self::Revoked,
            Action::Deleted => Self::Deleted,
        }
    }
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "ObjectiveLogEntry")]
pub struct GraphQLLogEntry {
    pub id: Uuid,
    pub action: GraphQLLogAction,
    /// Null when the reader may not see the objective, or it is gone.
    pub objective_id: Option<Uuid>,
    pub objective_title: Option<String>,
    pub task_id: Option<Uuid>,
    pub task_title: Option<String>,
    pub grant_id: Option<Uuid>,
    pub detail: Option<String>,
    /// Only the characters the reader holds, for a player.
    pub actor_ids: Vec<Uuid>,
    pub to_party: bool,
    pub by_name: String,
    pub created_at: DateTime<Utc>,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "ObjectiveLogPage")]
pub struct GraphQLLogPage {
    pub entries: Vec<GraphQLLogEntry>,
    /// Pass as `before` for the next page; null on the last one.
    pub next_before: Option<DateTime<Utc>>,
}

/// One read row as the API gives it.
pub fn entry(
    conn: &mut PgConnection,
    read: ReadRow,
    gm: bool,
) -> QueryResult<Option<GraphQLLogEntry>> {
    let ReadRow {
        row,
        objective_visible,
        task_visible,
        actor_ids,
    } = read;
    let Some(action) = Action::from_db(&row.action) else {
        return Ok(None);
    };
    let by_name = users::table
        .find(row.created_by)
        .select(users::username)
        .first::<String>(conn)
        .optional()?
        .unwrap_or_default();
    Ok(Some(GraphQLLogEntry {
        id: row.id,
        action: action.into(),
        objective_id: row.objective_id.filter(|_| objective_visible),
        // A deleted objective's steps keep its title for the Game Master.
        objective_title: Some(row.objective_title).filter(|_| gm || objective_visible),
        task_id: row.task_id.filter(|_| task_visible),
        task_title: row.task_title.filter(|_| gm || task_visible),
        grant_id: row.grant_id,
        // A grant's description is the recipient's to read; a step on
        // something hidden says nothing more.
        detail: row
            .detail
            .filter(|_| gm || objective_visible || row.grant_id.is_some()),
        actor_ids,
        to_party: row.to_party,
        by_name,
        created_at: row.created_at,
    }))
}

#[derive(Default)]
pub struct ObjectiveLogQuery;

#[async_graphql::Object]
impl ObjectiveLogQuery {
    /// Spec 106 (FR-026 to FR-029): the log, newest first, narrowed by
    /// objective, character and dates. `limit` is at most 100 (default 50).
    #[allow(clippy::too_many_arguments)]
    async fn objective_log(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        objective_id: Option<Uuid>,
        actor_id: Option<Uuid>,
        before: Option<DateTime<Utc>>,
        after: Option<DateTime<Utc>>,
        limit: Option<i32>,
    ) -> GraphQLResult<GraphQLLogPage> {
        let viewer = member_view(ctx, world_id).await?;
        let state = app_state(ctx)?;
        let dir = state.directories.systems_dir.clone();
        with_conn(state, move |conn| {
            let view = View::new(conn, viewer, world_id, &dir).map_err(db)?;
            let filter = LogFilter {
                objective_id,
                actor_id,
                before,
                after,
                limit: i64::from(limit.unwrap_or(50)),
            };
            let (rows, next_before) =
                read_log(conn, world_id, &view.sight, &view.held, &filter).map_err(db)?;
            let gm = view.runs_world();
            let mut entries = Vec::new();
            for read in rows {
                if let Some(e) = entry(conn, read, gm).map_err(db)? {
                    entries.push(e);
                }
            }
            Ok(GraphQLLogPage {
                entries,
                next_before,
            })
        })
        .await
    }
}
