//! Every few seconds: expire unanswered reviews, fail jobs whose worker went
//! quiet, cancel open jobs when the feature is off, forget old jobs
//! (research R4).

use std::time::Duration;

use uuid::Uuid;

use super::{RETENTION_DAYS, SILENCE_SECS, jobs};
use crate::state::AppState;

pub const PERIOD: Duration = Duration::from_secs(5);

pub fn spawn(state: AppState) {
    crate::background::spawn_periodic(
        crate::resilience::supervisor::LoopName::DndbeyondSweep,
        PERIOD,
        move || {
            let state = state.clone();
            async move {
                if let Err(e) = run_once(&state, None).await {
                    tracing::warn!(error = %e, "D&D Beyond import sweep failed");
                }
            }
        },
    )
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Swept {
    pub expired: Vec<Uuid>,
    pub interrupted: Vec<Uuid>,
    pub switched_off: Vec<Uuid>,
    pub purged: u64,
}

/// One pass. `only_user` scopes it for tests that share a database.
pub async fn run_once(state: &AppState, only_user: Option<Uuid>) -> Result<Swept, sqlx::Error> {
    let mut conn = crate::db::acquire(&state.pg).await?;
    let mut swept = Swept {
        expired: ids(jobs::expire_reviews(&mut conn, only_user).await?),
        interrupted: ids(jobs::fail_silent(&mut conn, SILENCE_SECS, only_user).await?),
        ..Swept::default()
    };
    if !super::enabled(state).await.unwrap_or(true) {
        swept.switched_off = ids(jobs::cancel_all_open(&mut conn, only_user).await?);
    }
    if only_user.is_none() {
        swept.purged = jobs::purge_ended(&mut conn, RETENTION_DAYS).await?;
    }
    drop(conn);
    for id in swept
        .expired
        .iter()
        .chain(&swept.interrupted)
        .chain(&swept.switched_off)
    {
        state.dndbeyond.changed(*id);
    }
    state.dndbeyond.tidy();
    Ok(swept)
}

fn ids(ended: Vec<jobs::Ended>) -> Vec<Uuid> {
    ended.into_iter().map(|e| e.id).collect()
}
