//! Spec 125 (research D7): which waiting job a generator takes next.
//! Members take turns; a sharer-first share's job yields to the sharer's
//! own. A running job is never in the list, so it is never touched.

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// A job a generator may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub job_id: Uuid,
    /// Who asked (the generator's owner for their own jobs).
    pub asker: Uuid,
    pub queued_at: DateTime<Utc>,
    /// `None`: the generator owner's own job. `Some(sharer_first)`: a job
    /// through a share, and whether that share puts the sharer first.
    pub sharer_first: Option<bool>,
}

/// Each candidate's turn: its place among its asker's waiting jobs
/// (0 for the oldest).
fn turns(candidates: &[Candidate]) -> Vec<usize> {
    candidates
        .iter()
        .map(|c| {
            candidates
                .iter()
                .filter(|o| o.asker == c.asker && (o.queued_at, o.job_id) < (c.queued_at, c.job_id))
                .count()
        })
        .collect()
}

/// The queue's order: by each job's turn among its asker's waiting jobs,
/// then by when it was queued.
pub fn order(candidates: &[Candidate]) -> Vec<Uuid> {
    let turns = turns(candidates);
    let mut keyed: Vec<(usize, DateTime<Utc>, Uuid)> = candidates
        .iter()
        .zip(turns)
        .map(|(c, turn)| (turn, c.queued_at, c.job_id))
        .collect();
    keyed.sort();
    keyed.into_iter().map(|(_, _, id)| id).collect()
}

/// The job to take now, if any: while the owner has a job of their own
/// waiting, a sharer-first share's jobs wait behind it.
pub fn pick(candidates: &[Candidate]) -> Option<Uuid> {
    let own_waiting = candidates.iter().any(|c| c.sharer_first.is_none());
    let open: Vec<Candidate> = candidates
        .iter()
        .filter(|c| !(own_waiting && c.sharer_first == Some(true)))
        .cloned()
        .collect();
    order(&open).into_iter().next()
}
