//! Spec 125 (research D15, FR-052): what the instance counts about sharing.
//! Labels come from fixed lists, so no world, person, share, key or prompt
//! is ever a label; anything off a list counts as `other`.

use opentelemetry::KeyValue;

const EVENTS: &[&str] = &["started", "changed", "paused", "resumed", "ended"];

const END_REASONS: &[&str] = &[
    "stopped",
    "stopped_by_gm",
    "sharing_turned_off",
    "connection_revoked",
    "sharer_left",
];

const OUTCOMES: &[&str] = &[
    "admitted",
    "awaiting",
    "approved",
    "declined",
    "lapsed",
    "stopped",
    "refused_cap",
    "refused_paused",
    "refused_target",
    "refused_off",
    "refused_offline",
];

fn bounded(value: &str, list: &[&'static str]) -> &'static str {
    list.iter()
        .find(|v| **v == value)
        .copied()
        .unwrap_or("other")
}

/// A share started, changed, paused, resumed or ended (with why).
pub fn share_event(event: &str, reason: Option<&str>) {
    shares(event, reason, 1);
}

/// `count` shares had `event` at once (the sweep's trigger-ended shares).
pub fn shares(event: &str, reason: Option<&str>, count: u64) {
    if count == 0 {
        return;
    }
    if let Some(r) = crate::telemetry::instruments::recorders() {
        let mut labels = vec![KeyValue::new("event", bounded(event, EVENTS))];
        if let Some(reason) = reason {
            labels.push(KeyValue::new("reason", bounded(reason, END_REASONS)));
        }
        r.connection_sharing_shares.add(count, &labels);
    }
}

/// A request through a share reached `outcome`.
pub fn request(outcome: &str) {
    if let Some(r) = crate::telemetry::instruments::recorders() {
        r.connection_sharing_requests
            .add(1, &[KeyValue::new("outcome", bounded(outcome, OUTCOMES))]);
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn a_label_off_its_list_is_other() {
        assert_eq!(bounded("started", EVENTS), "started");
        assert_eq!(bounded("stopped_by_gm", END_REASONS), "stopped_by_gm");
        assert_eq!(bounded("refused_cap", OUTCOMES), "refused_cap");
        assert_eq!(
            bounded("The Sunken Crypt", EVENTS),
            "other",
            "never a world"
        );
        assert_eq!(
            bounded("01a28634-ba1d-7000-8000-000000000000", OUTCOMES),
            "other",
            "never an id"
        );
    }
}

/// When the sweep last looked for shares ended by a trigger.
static TRIGGERS_SEEN_UNTIL: std::sync::Mutex<Option<chrono::DateTime<chrono::Utc>>> =
    std::sync::Mutex::new(None);

/// Counts the shares the database's triggers ended since the last look
/// (a key revoked, a sharer gone from the world: research D15), as a
/// trigger cannot call the meter. The first look only sets the mark.
pub async fn count_ended_by_triggers(conn: &mut sqlx::PgConnection) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now();
    let since = {
        let mut mark = TRIGGERS_SEEN_UNTIL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let since = *mark;
        *mark = Some(now);
        since
    };
    let Some(since) = since else {
        return Ok(());
    };
    let ended = sqlx::query!(
        r#"SELECT ended_reason AS "reason!", count(*) AS "n!" FROM connection_shares
           WHERE ended_at > $1 AND ended_at <= $2
             AND ended_reason IN ('connection_revoked', 'sharer_left')
           GROUP BY ended_reason"#,
        since,
        now
    )
    .fetch_all(&mut *conn)
    .await?;
    for row in ended {
        shares("ended", Some(&row.reason), row.n as u64);
    }
    Ok(())
}
