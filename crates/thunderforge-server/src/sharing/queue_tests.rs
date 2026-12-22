//! Spec 125 T007 (research D7, D20): the order a generator takes the jobs
//! waiting for it. No database.

use chrono::{Duration, TimeZone, Utc};
use uuid::Uuid;

use super::queue::{self, Candidate};

fn at(s: i64) -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 21, 0, 0, 0).unwrap() + Duration::seconds(s)
}

/// A job of `asker`'s, queued at `s`; `share` is `Some(sharer_first)` for a
/// shared job, `None` for the generator owner's own.
fn job(asker: Uuid, s: i64, share: Option<bool>) -> Candidate {
    Candidate {
        job_id: Uuid::now_v7(),
        asker,
        queued_at: at(s),
        sharer_first: share,
        served: 0,
    }
}

#[test]
fn nothing_waiting_picks_nothing() {
    assert_eq!(queue::pick(&[]), None);
}

#[test]
fn askers_take_turns_by_when_they_were_queued() {
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let a1 = job(a, 0, Some(false));
    let a2 = job(a, 1, Some(false));
    let b1 = job(b, 2, Some(false));
    let order = queue::order(&[a1.clone(), a2.clone(), b1.clone()]);
    assert_eq!(order, vec![a1.job_id, b1.job_id, a2.job_id]);
}

#[test]
fn a_sharer_first_shares_job_yields_to_a_waiting_own_job() {
    let (owner, b) = (Uuid::now_v7(), Uuid::now_v7());
    let shared = job(b, 0, Some(true));
    let own = job(owner, 5, None);
    assert_eq!(queue::pick(&[shared, own.clone()]), Some(own.job_id));
}

#[test]
fn a_share_that_is_not_sharer_first_competes_in_turn_with_own_jobs() {
    let (owner, b) = (Uuid::now_v7(), Uuid::now_v7());
    let shared = job(b, 0, Some(false));
    let own = job(owner, 5, None);
    assert_eq!(
        queue::pick(&[own.clone(), shared.clone()]),
        Some(shared.job_id)
    );
}

#[test]
fn one_asker_with_three_waits_behind_one_job_of_each_other_asker() {
    // SC-005: five askers at once, one of them asking three times. Its
    // three run 1st, 6th and 7th at most: never behind more than one job
    // of each other member.
    let heavy = Uuid::now_v7();
    let mut jobs = vec![
        job(heavy, 0, Some(false)),
        job(heavy, 1, Some(false)),
        job(heavy, 2, Some(false)),
    ];
    for n in 0..4 {
        jobs.push(job(Uuid::now_v7(), 10 + n, Some(false)));
    }
    let heavy_ids: Vec<Uuid> = jobs[..3].iter().map(|j| j.job_id).collect();
    // The order the queue holds them in (D7: by turn, then by when they
    // were queued); a member never has more than their in-flight limit
    // waiting, so this is the order they run (D20).
    let order = queue::order(&jobs);
    let places: Vec<usize> = heavy_ids
        .iter()
        .map(|id| order.iter().position(|o| o == id).unwrap() + 1)
        .collect();
    assert_eq!(places, vec![1, 6, 7], "{order:?}");
}

#[test]
fn turns_already_had_this_round_count() {
    // B asked three times before the others; B's first is made, so B's
    // second, though queued first, waits behind everyone who has not had a
    // turn yet (SC-005 across claims, not within one).
    let (b, c, d) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let b2 = Candidate {
        served: 1,
        ..job(b, 1, Some(false))
    };
    let b3 = Candidate {
        served: 1,
        ..job(b, 2, Some(false))
    };
    let c1 = job(c, 3, Some(false));
    let d1 = job(d, 4, Some(false));
    let order = queue::order(&[b2.clone(), b3.clone(), c1.clone(), d1.clone()]);
    assert_eq!(order, vec![c1.job_id, d1.job_id, b2.job_id, b3.job_id]);
}
