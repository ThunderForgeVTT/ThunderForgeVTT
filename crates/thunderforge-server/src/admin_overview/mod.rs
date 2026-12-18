//! Spec 115 US1: what the admin overview says first.
//!
//! **Needs attention** collects what is waiting on an administrator from the
//! places that already know: readiness gaps, moderation cases on a clock, open
//! legal enquiries, feedback not passed on, and mail that did not go.
//! **Health** asks four parts how they are, each under its own three-second
//! limit, so one slow part never holds the page.
//!
//! Derived on every read, never stored.

pub mod graphql;
pub mod health;

use chrono::{DateTime, Utc};

use crate::readiness::ReadinessReport;
use crate::settings::registry::declaration;
use crate::settings::sections::section_for_group;
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttentionKind {
    // Declaration order is the tie-break after deadline: the duty with a
    // clock outranks the one without.
    ModerationDeadline,
    LegalEnquiry,
    CapabilityGap,
    MailUndelivered,
    FeedbackUnsent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttentionItem {
    pub kind: AttentionKind,
    pub count: i64,
    pub earliest_deadline: Option<DateTime<Utc>>,
    pub sentence: String,
    pub section: &'static str,
    pub anchor: Option<String>,
}

/// Deadline first (soonest first, none last), then kind.
pub fn ordered(mut items: Vec<AttentionItem>) -> Vec<AttentionItem> {
    items.sort_by(|a, b| {
        let deadline = match (a.earliest_deadline, b.earliest_deadline) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        deadline.then(a.kind.cmp(&b.kind))
    });
    items
}

fn plural(count: i64, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

/// One item per capability the instance asked for and cannot do yet.
pub fn capability_items(readiness: &ReadinessReport) -> Vec<AttentionItem> {
    readiness
        .capabilities
        .iter()
        .filter(|c| c.applicable && !c.available && !c.gaps.is_empty())
        .map(|c| {
            let first = &c.gaps[0];
            let section =
                declaration(&first.setting_key).map_or("other", |d| section_for_group(d.group));
            AttentionItem {
                kind: AttentionKind::CapabilityGap,
                count: c.gaps.len() as i64,
                earliest_deadline: None,
                sentence: format!("{}: {}", c.label, first.what_to_set),
                section,
                anchor: Some(first.setting_key.clone()),
            }
        })
        .collect()
}

/// The counted items: each one query, each skipped when it is zero.
async fn counted_items(state: &AppState) -> Result<Vec<AttentionItem>, String> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|e| format!("Failed to get DB connection: {e}"))?;
    let mut items = Vec::new();

    // A case whose latest step is a counter-notice is on a statutory clock:
    // received means it is waiting to be forwarded, forwarded means content
    // comes back at `restoration_due_at` unless the administrator acts.
    let cases = sqlx::query!(
        r#"SELECT COUNT(*) AS "count!", MIN(restoration_due_at) AS due
           FROM (SELECT DISTINCT ON (case_id) case_id, action_type, restoration_due_at
                 FROM content_moderation_actions
                 ORDER BY case_id, created_at DESC) latest
           WHERE action_type = $1 OR action_type = $2"#,
        crate::moderation::action_type::COUNTER_NOTICE_RECEIVED,
        crate::moderation::action_type::COUNTER_NOTICE_FORWARDED,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| format!("Failed to count moderation cases: {e}"))?;
    if cases.count > 0 {
        items.push(AttentionItem {
            kind: AttentionKind::ModerationDeadline,
            count: cases.count,
            earliest_deadline: cases.due,
            sentence: format!(
                "{} with a counter-notice awaiting a decision",
                plural(cases.count, "moderation case", "moderation cases")
            ),
            section: "moderation",
            anchor: None,
        });
    }

    let enquiries = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM legal_enquiries WHERE status = $1"#,
        crate::legal_intake::EnquiryStatus::Open.as_db_str(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| format!("Failed to count legal enquiries: {e}"))?;
    if enquiries > 0 {
        items.push(AttentionItem {
            kind: AttentionKind::LegalEnquiry,
            count: enquiries,
            earliest_deadline: None,
            sentence: format!(
                "{} open",
                plural(enquiries, "legal enquiry", "legal enquiries")
            ),
            section: "legal",
            anchor: Some("enquiries".to_string()),
        });
    }

    let mail = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM mail_outbox WHERE state = $1 OR state = $2"#,
        crate::mail::outbox::OutboxState::Blocked.as_str(),
        crate::mail::outbox::OutboxState::Failed.as_str(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| format!("Failed to count undelivered mail: {e}"))?;
    if mail > 0 {
        items.push(AttentionItem {
            kind: AttentionKind::MailUndelivered,
            count: mail,
            earliest_deadline: None,
            sentence: format!("{} not delivered", plural(mail, "email", "emails")),
            section: "mail",
            anchor: Some("outbox".to_string()),
        });
    }

    let feedback = sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "count!" FROM feedback_submissions
           WHERE delivery_state = $1 OR delivery_state = $2"#,
        crate::feedback::DeliveryState::Pending.as_str(),
        crate::feedback::DeliveryState::Abandoned.as_str(),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| format!("Failed to count undelivered feedback: {e}"))?;
    if feedback > 0 {
        items.push(AttentionItem {
            kind: AttentionKind::FeedbackUnsent,
            count: feedback,
            earliest_deadline: None,
            sentence: format!(
                "{} not yet passed on",
                plural(feedback, "feedback report", "feedback reports")
            ),
            section: "legal",
            anchor: Some("feedback".to_string()),
        });
    }

    Ok(items)
}

/// Everything waiting on an administrator, deadline first.
pub async fn attention(state: &AppState) -> Result<Vec<AttentionItem>, String> {
    let readiness = crate::readiness::report(state).await?;
    let mut items = capability_items(&readiness);
    items.extend(counted_items(state).await?);
    Ok(ordered(items))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readiness::{CapabilityReport, Gap};

    fn item(kind: AttentionKind, deadline: Option<i64>) -> AttentionItem {
        AttentionItem {
            kind,
            count: 1,
            earliest_deadline: deadline.map(|s| DateTime::from_timestamp(s, 0).unwrap()),
            sentence: String::new(),
            section: "other",
            anchor: None,
        }
    }

    #[test]
    fn deadlines_come_first_soonest_first_then_kind() {
        let got = ordered(vec![
            item(AttentionKind::FeedbackUnsent, None),
            item(AttentionKind::ModerationDeadline, Some(200)),
            item(AttentionKind::CapabilityGap, None),
            item(AttentionKind::ModerationDeadline, Some(100)),
            item(AttentionKind::LegalEnquiry, None),
        ]);
        let kinds: Vec<_> = got
            .iter()
            .map(|i| (i.kind, i.earliest_deadline.map(|d| d.timestamp())))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (AttentionKind::ModerationDeadline, Some(100)),
                (AttentionKind::ModerationDeadline, Some(200)),
                (AttentionKind::LegalEnquiry, None),
                (AttentionKind::CapabilityGap, None),
                (AttentionKind::FeedbackUnsent, None),
            ]
        );
    }

    fn report(applicable: bool, available: bool) -> ReadinessReport {
        ReadinessReport {
            capabilities: vec![CapabilityReport {
                key: "send_mail",
                label: "Send mail",
                available,
                applicable,
                gaps: vec![Gap {
                    setting_key: "mail.host".to_string(),
                    env_var: Some("THUNDERFORGE_SMTP_HOST".to_string()),
                    what_to_set: "Set the mail server's host.".to_string(),
                    what_is_limited: "No mail is sent.".to_string(),
                }],
            }],
            fully_configured: false,
            unrecognised_settings: Vec::new(),
            source_flips: Vec::new(),
        }
    }

    #[test]
    fn a_gap_points_at_the_section_its_setting_lives_in() {
        let items = capability_items(&report(true, false));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].section, "mail");
        assert_eq!(items[0].anchor.as_deref(), Some("mail.host"));
        assert!(items[0].sentence.starts_with("Send mail: "));
    }

    #[test]
    fn a_duty_the_instance_does_not_owe_is_not_attention() {
        assert!(capability_items(&report(false, false)).is_empty());
        assert!(capability_items(&report(true, true)).is_empty());
    }
}
