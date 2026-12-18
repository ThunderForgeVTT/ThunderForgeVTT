//! The overview's Health: four parts, asked at once, each given three seconds.
//!
//! A part that does not answer in time says so (`TimedOut`) rather than
//! holding the page. Storage is a network round trip, so its answer is kept
//! for a minute.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use crate::state::AppState;

pub const PART_TIMEOUT: Duration = Duration::from_secs(3);
const STORAGE_CACHE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Database,
    Storage,
    Mail,
    Telemetry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    Failing,
    Off,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthPart {
    pub part: Part,
    pub state: State,
    pub checked_at: DateTime<Utc>,
    /// What people notice, in a sentence.
    pub sentence: String,
}

fn part(part: Part, state: State, sentence: impl Into<String>) -> HealthPart {
    HealthPart {
        part,
        state,
        checked_at: Utc::now(),
        sentence: sentence.into(),
    }
}

/// `check`, or `TimedOut` once `limit` has passed.
pub async fn within<F>(which: Part, limit: Duration, check: F) -> HealthPart
where
    F: std::future::Future<Output = HealthPart>,
{
    match tokio::time::timeout(limit, check).await {
        Ok(answer) => answer,
        Err(_) => part(
            which,
            State::TimedOut,
            format!("No answer within {} seconds.", limit.as_secs()),
        ),
    }
}

async fn database(state: &AppState) -> HealthPart {
    let answer = async {
        let mut conn = crate::db::acquire(&state.pg)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query_scalar!(r#"SELECT 1 AS "one!""#)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| e.to_string())
    }
    .await;
    match answer {
        Ok(_) => part(Part::Database, State::Ok, "The database answers."),
        Err(_) => part(
            Part::Database,
            State::Failing,
            "The database does not answer: nothing can be saved.",
        ),
    }
}

static STORAGE: Mutex<Option<(Instant, HealthPart)>> = Mutex::new(None);

async fn storage(state: &AppState) -> HealthPart {
    if let Some((at, cached)) = STORAGE.lock().ok().and_then(|g| g.clone())
        && at.elapsed() < STORAGE_CACHE
    {
        return cached;
    }
    let cfg = crate::storage::rustfs::RustFsConfig::resolve(state).await;
    let outcome = match crate::storage::rustfs::ensure_bucket(&cfg).await {
        Ok(()) => crate::storage::rustfs::health_check(&cfg).await,
        Err(error) => Err(error),
    };
    let answer = match outcome {
        Ok(()) => part(
            Part::Storage,
            State::Ok,
            "File storage stores and serves files.",
        ),
        Err(_) => part(
            Part::Storage,
            State::Failing,
            "File storage does not answer: maps and images cannot be uploaded.",
        ),
    };
    if let Ok(mut g) = STORAGE.lock() {
        *g = Some((Instant::now(), answer.clone()));
    }
    answer
}

async fn mail(state: &AppState) -> HealthPart {
    let settings = match crate::settings::resolve_all(state).await {
        Ok(s) => s,
        Err(_) => return part(Part::Mail, State::Failing, "Mail settings cannot be read."),
    };
    let on = settings
        .value("mail.enabled")
        .and_then(crate::settings::validate::parse_bool)
        .unwrap_or(false);
    if !on {
        return part(Part::Mail, State::Off, "Mail is off: nothing is sent.");
    }
    let last = async {
        let mut conn = crate::db::acquire(&state.pg).await.ok()?;
        sqlx::query_scalar!(
            "SELECT state FROM mail_outbox WHERE last_attempt_at IS NOT NULL
             ORDER BY last_attempt_at DESC LIMIT 1"
        )
        .fetch_optional(&mut *conn)
        .await
        .ok()
        .flatten()
    }
    .await;
    match last.as_deref() {
        Some("failed") | Some("blocked") => part(
            Part::Mail,
            State::Failing,
            "The last email was not delivered: sign-in links and invites may not arrive.",
        ),
        Some(_) => part(Part::Mail, State::Ok, "The last email was delivered."),
        None => part(
            Part::Mail,
            State::Ok,
            "Mail is on; nothing has been sent yet.",
        ),
    }
}

fn telemetry(state: &AppState) -> HealthPart {
    if !state.telemetry.enabled {
        return part(
            Part::Telemetry,
            State::Off,
            "Telemetry is off (TELEMETRY=false).",
        );
    }
    if !crate::telemetry::gate::is_open() {
        return part(
            Part::Telemetry,
            State::Off,
            "Telemetry is switched off here: nothing is sent.",
        );
    }
    let destination = state
        .telemetry
        .server_endpoint
        .clone()
        .unwrap_or_else(|| "nowhere".to_string());
    part(
        Part::Telemetry,
        State::Ok,
        format!("Telemetry goes to {destination}."),
    )
}

/// All four parts, asked at once.
pub async fn health(state: &AppState) -> Vec<HealthPart> {
    let (db, store, mail) = tokio::join!(
        within(Part::Database, PART_TIMEOUT, database(state)),
        within(Part::Storage, PART_TIMEOUT, storage(state)),
        within(Part::Mail, PART_TIMEOUT, mail(state)),
    );
    vec![db, store, mail, telemetry(state)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_part_that_does_not_answer_in_time_says_so() {
        let slow = async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            part(Part::Storage, State::Ok, "late")
        };
        let got = within(Part::Storage, Duration::from_millis(20), slow).await;
        assert_eq!(got.state, State::TimedOut);
        assert_eq!(got.part, Part::Storage);
    }

    #[tokio::test]
    async fn a_part_that_answers_in_time_is_its_answer() {
        let quick = async { part(Part::Database, State::Ok, "fine") };
        let got = within(Part::Database, PART_TIMEOUT, quick).await;
        assert_eq!(got.state, State::Ok);
        assert_eq!(got.sentence, "fine");
    }
}
