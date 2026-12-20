//! Apply: several settings at once, all or none, as one change set
//! (spec 115 FR-017, FR-021, research R4-R5).
//!
//! # Why a bulk write exists now
//!
//! Spec 040 kept one key, one write, one refusal, and the one-key mutation
//! stays exactly that. A guided setup is the case it cannot serve: mail's host,
//! port, security and password only work together, and the owner ruled
//! (2026-12-17) that nothing goes live half-configured. So this validates every
//! change first, returns every refusal keyed by its setting when there is any,
//! and otherwise writes every row and its record in one transaction sharing one
//! `change_set_id`.
//!
//! # Feature switches
//!
//! Switching a card's switch on also switches on every card it needs, in the
//! same transaction, and says which (owner, 2026-12-17: "Also turned on: …").
//! A needed card locked off by the environment, or an unmet capability, refuses
//! the whole change.
//!
//! # What it will not write
//!
//! Manifest-backed and access-policy keys keep their own write paths, which are
//! not one transaction with a row; they are refused here with a sentence saying
//! to change them on their own. No guided setup uses one.

use std::collections::BTreeMap;

use chrono::Utc;
use sqlx::Connection as _;
use uuid::Uuid;

use super::changes::{ChangeSource, insert_change, recorded_values};
use super::feature_cards::{
    FEATURE_CARDS, FeatureCard, card_for_switch, is_on, locked_off_by, needs_closure,
};
use super::registry::{Backing, Capability, declaration};
use super::resolver::{Resolved, Settings, encrypt, resolve_all};
use super::validate::{parse_bool, validate};
use crate::db;
use crate::models::NewInstanceSettingChange;
use crate::state::AppState;

/// One requested change. `value: None` clears the stored value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub key: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub key: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct Applied {
    pub change_set_id: Uuid,
    pub settings: Vec<Resolved>,
    /// Card ids switched on because something asked for needed them.
    pub also_turned_on: Vec<&'static str>,
}

/// One accepted change, ready to write.
#[derive(Debug, Clone)]
struct Planned {
    key: &'static str,
    accepted: Option<String>,
    secret: bool,
    previous: Option<String>,
}

/// The pure half: what would be written, or every reason it would not.
///
/// `capability_available` answers whether a capability works on this instance
/// right now; it is a parameter so the rule is testable without a database.
fn plan(
    settings: &Settings,
    cards: &[FeatureCard],
    changes: &[Change],
    capability_available: &dyn Fn(Capability) -> Option<String>,
) -> Result<(Vec<Planned>, Vec<&'static str>), Vec<Refusal>> {
    let mut refusals = Vec::new();
    let mut planned: BTreeMap<&'static str, Planned> = BTreeMap::new();
    let mut also: Vec<&'static str> = Vec::new();

    let refuse = |refusals: &mut Vec<Refusal>, key: &str, reason: String| {
        refusals.push(Refusal {
            key: key.to_string(),
            reason,
        });
    };

    for change in changes {
        let Some(d) = declaration(&change.key) else {
            refuse(
                &mut refusals,
                &change.key,
                format!("`{}` is not a setting this instance declares.", change.key),
            );
            continue;
        };
        if !matches!(d.backing, Backing::Row) {
            refuse(
                &mut refusals,
                d.key,
                format!("`{}` is changed on its own, not as part of a set.", d.key),
            );
            continue;
        }
        if let Some(name) = d.env_name_in_use() {
            refuse(
                &mut refusals,
                d.key,
                format!(
                    "`{}` is fixed by the environment variable `{name}` and cannot be changed here.",
                    d.key
                ),
            );
            continue;
        }
        let accepted = match change.value.as_deref() {
            Some(raw) => match validate(d, raw) {
                Ok(v) => Some(v),
                Err(reason) => {
                    refuse(&mut refusals, d.key, reason);
                    continue;
                }
            },
            None => None,
        };
        planned.insert(
            d.key,
            Planned {
                key: d.key,
                accepted,
                secret: d.secret,
                previous: settings.value(d.key).map(str::to_string),
            },
        );
    }

    // Feature switches turned on: their needs come with them.
    let switching_on: Vec<&FeatureCard> = planned
        .values()
        .filter(|p| p.accepted.as_deref().and_then(parse_bool) == Some(true))
        .filter_map(|p| cards.iter().find(|c| c.switch_key == p.key))
        .collect();
    for card in switching_on {
        if let Some(lock) = locked_off_by(card) {
            refuse(
                &mut refusals,
                card.switch_key,
                format!(
                    "{} is turned off by `{lock}` in the environment.",
                    card.name
                ),
            );
            continue;
        }
        for capability in card.needs_capabilities {
            if let Some(sentence) = capability_available(*capability) {
                refuse(
                    &mut refusals,
                    card.switch_key,
                    format!("{} needs this first: {sentence}", card.name),
                );
            }
        }
        for need_id in needs_closure(cards, card.id) {
            let Some(need) = cards.iter().find(|c| c.id == need_id) else {
                continue;
            };
            let already = planned.get(need.switch_key).map_or_else(
                || is_on(settings, need),
                |p| p.accepted.as_deref().and_then(parse_bool) == Some(true),
            );
            if already {
                continue;
            }
            let fixed = declaration(need.switch_key).and_then(|d| d.env_name_in_use());
            if let Some(name) = fixed.map(str::to_string).or_else(|| locked_off_by(need)) {
                refuse(
                    &mut refusals,
                    card.switch_key,
                    format!(
                        "{} needs {}, which is turned off by `{name}` in the environment.",
                        card.name, need.name
                    ),
                );
                continue;
            }
            planned.insert(
                need.switch_key,
                Planned {
                    key: need.switch_key,
                    accepted: Some("true".to_string()),
                    secret: false,
                    previous: settings.value(need.switch_key).map(str::to_string),
                },
            );
            if !also.contains(&need.id) {
                also.push(need.id);
            }
        }
    }

    if refusals.is_empty() {
        Ok((planned.into_values().collect(), also))
    } else {
        Err(refusals)
    }
}

/// Validate every change, then write all of them in one transaction, or none.
pub async fn apply_settings(
    state: &AppState,
    changes: &[Change],
    actor: Option<Uuid>,
) -> Result<Result<Applied, Vec<Refusal>>, String> {
    let before = resolve_all(state).await?;
    let readiness = crate::readiness::report(state).await?;
    let available = |c: Capability| -> Option<String> {
        let report = readiness.capabilities.iter().find(|r| r.key == c.key())?;
        if report.available || !report.applicable {
            return None;
        }
        Some(
            report
                .gaps
                .first()
                .map_or_else(|| report.label.to_string(), |g| g.what_to_set.clone()),
        )
    };
    let (planned, also) = match plan(&before, FEATURE_CARDS, changes, &available) {
        Ok(p) => p,
        Err(refusals) => return Ok(Err(refusals)),
    };

    let change_set_id = Uuid::now_v7();
    let now = Utc::now().naive_utc();
    let mut rows = Vec::with_capacity(planned.len());
    for p in &planned {
        let d = declaration(p.key).ok_or("A planned key stopped being declared.")?;
        let stored = match (&p.accepted, p.secret) {
            (Some(plain), true) => Some(encrypt(state, plain)?),
            (Some(plain), false) => Some(plain.clone()),
            (None, _) => None,
        };
        let (previous_value, new_value) =
            recorded_values(d, p.previous.as_deref(), p.accepted.as_deref());
        rows.push((
            p.key,
            stored,
            NewInstanceSettingChange {
                id: Uuid::now_v7(),
                key: p.key.to_string(),
                previous_value,
                new_value,
                redacted: p.secret,
                changed_by: actor,
                changed_at: now,
                source: ChangeSource::Admin.as_db_str().to_string(),
                change_set_id: Some(change_set_id),
            },
        ));
    }

    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;
    let written: Result<(), sqlx::Error> = async {
        let mut tx = conn.begin().await?;
        for (key, stored, record) in &rows {
            match stored {
                Some(value) => {
                    sqlx::query!(
                        "INSERT INTO instance_settings (key, value, updated_by, updated_at, created_by, created_at)
                         VALUES ($1, $2, $3, $4, $3, $4)
                         ON CONFLICT (key) DO UPDATE
                         SET value = EXCLUDED.value, updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at",
                        key,
                        value,
                        actor,
                        now,
                    )
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query!("DELETE FROM instance_settings WHERE key = $1", key)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            insert_change(&mut tx, record).await?;
        }
        tx.commit().await
    }
    .await;
    drop(conn);
    written.map_err(|_| "Failed to apply the settings".to_string())?;

    let after = resolve_all(state).await?;
    super::changes::after_write(&after, planned.iter().map(|p| p.key));
    Ok(Ok(Applied {
        change_set_id,
        settings: planned
            .iter()
            .filter_map(|p| after.get(p.key).cloned())
            .collect(),
        also_turned_on: also,
    }))
}

/// The card a switch belongs to, for callers that render one.
pub fn card_of(key: &str) -> Option<&'static FeatureCard> {
    card_for_switch(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(key: &str, value: &str) -> Change {
        Change {
            key: key.to_string(),
            value: Some(value.to_string()),
        }
    }

    fn all_available(_: Capability) -> Option<String> {
        None
    }

    /// The variables these keys could be fixed by, unset on this thread so a
    /// developer's `.env` cannot decide the outcome.
    const UNSET: &[(&str, Option<&str>)] = &[
        ("THUNDERFORGE_SMTP_PORT", None),
        ("THUNDERFORGE_SMTP_HOST", None),
        ("THUNDERFORGE_SMTP_ENABLED", None),
        ("THUNDERFORGE_IMAGEGEN_DAILY_PER_USER", None),
        ("THUNDERFORGE_IMAGEGEN_TIMEOUT_SECONDS", None),
        ("THUNDERFORGE_FEATURE_IMAGE_GENERATION", None),
        ("THUNDERFORGE_TELEMETRY_SWITCH", None),
        ("TELEMETRY", None),
    ];

    fn guarded(body: impl FnOnce()) {
        crate::settings::test_env::thread_env(UNSET, body);
    }

    #[test]
    fn every_refusal_is_returned_and_nothing_is_planned() {
        guarded(|| {
            let refused = plan(
                &Settings::default(),
                FEATURE_CARDS,
                &[
                    change("mail.port", "99999999"),
                    change("no.such.key", "x"),
                    change("mail.host", "smtp.example.org"),
                ],
                &all_available,
            )
            .unwrap_err();
            let keys: Vec<_> = refused.iter().map(|r| r.key.as_str()).collect();
            assert_eq!(keys, vec!["mail.port", "no.such.key"]);
        });
    }

    #[test]
    fn a_valid_set_is_planned_whole() {
        guarded(|| {
            let (planned, also) = plan(
                &Settings::default(),
                FEATURE_CARDS,
                &[
                    change("imagegen.daily_per_user", "12"),
                    change("imagegen.timeout_seconds", "90"),
                ],
                &all_available,
            )
            .unwrap();
            assert_eq!(planned.len(), 2);
            assert!(also.is_empty());
        });
    }

    #[test]
    fn a_needed_card_is_switched_on_with_the_one_asked_for() {
        // By id, not position: a card added to the list moves the others.
        let mail = *crate::settings::feature_cards::card("mail").expect("the mail card");
        let cards = [
            FeatureCard {
                needs: &["mail"],
                ..FEATURE_CARDS[0]
            },
            mail,
        ];
        guarded(|| {
            let (planned, also) = plan(
                &Settings::default(),
                &cards,
                &[change("feature.image_generation", "true")],
                &all_available,
            )
            .unwrap();
            assert_eq!(also, vec!["mail"]);
            assert!(
                planned
                    .iter()
                    .any(|p| p.key == "mail.enabled" && p.accepted.as_deref() == Some("true"))
            );
        });
    }

    #[test]
    fn an_unmet_capability_refuses_the_switch() {
        guarded(|| {
            let refused = plan(
                &Settings::default(),
                FEATURE_CARDS,
                &[change("feature.image_generation", "true")],
                &|c| (c == Capability::StoreAssets).then(|| "Set the storage bucket.".to_string()),
            )
            .unwrap_err();
            assert_eq!(refused[0].key, "feature.image_generation");
            assert!(refused[0].reason.contains("Set the storage bucket."));
        });
    }

    #[test]
    fn telemetry_cannot_be_switched_on_against_the_environment() {
        let mut vars = UNSET.to_vec();
        vars.push(("TELEMETRY", Some("false")));
        crate::settings::test_env::thread_env(&vars, || {
            let refused = plan(
                &Settings::default(),
                FEATURE_CARDS,
                &[change("telemetry.enabled", "true")],
                &all_available,
            )
            .unwrap_err();
            assert!(refused[0].reason.contains("TELEMETRY=false"));
        });
    }

    #[test]
    fn switching_off_needs_nothing() {
        guarded(|| {
            let (planned, also) = plan(
                &Settings::default(),
                FEATURE_CARDS,
                &[change("feature.image_generation", "false")],
                &|_| Some("never asked".to_string()),
            )
            .unwrap();
            assert_eq!(planned.len(), 1);
            assert!(also.is_empty());
        });
    }
}
