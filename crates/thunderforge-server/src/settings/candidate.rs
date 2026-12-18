//! Values typed but not saved, overlaid for one test (spec 115 R6, FR-020).
//!
//! A guided setup tests what the operator entered before anything is
//! written: the mail test sends through the candidate server, the storage
//! test reaches the candidate store. The candidate is used for that one
//! test and dropped. Nothing here writes.
//!
//! The rules, in the order they are checked:
//! - a key outside the test's own settings is refused, so a mail test cannot
//!   be used to read anything else back;
//! - an undeclared key is refused;
//! - a key the environment fixed keeps the environment's value (it wins
//!   everywhere else, so a test that ignored it would prove nothing);
//! - a blank secret means "use what is stored", the same thing a blank
//!   secret field means when it is saved;
//! - anything else is validated by the rules a save applies.

use super::registry::declaration;
use super::resolver::{Settings, Source};
use super::validate::validate;

/// One unsaved value. `None` clears it for the test.
#[derive(Debug, Clone)]
pub struct CandidateValue {
    pub key: String,
    pub value: Option<String>,
}

/// `settings` with `candidate` laid over it, or the first reason it cannot
/// be. `prefix` is the test's own settings, e.g. `"mail."`.
pub fn overlay(
    settings: &Settings,
    candidate: &[CandidateValue],
    prefix: &str,
) -> Result<Settings, String> {
    let mut values = Vec::new();
    for entry in candidate {
        if !entry.key.starts_with(prefix) {
            return Err(format!(
                "`{}` is not one of the settings this test uses.",
                entry.key
            ));
        }
        let Some(declared) = declaration(&entry.key) else {
            return Err(format!("`{}` is not a setting.", entry.key));
        };
        if settings
            .get(declared.key)
            .is_some_and(|r| r.source == Source::Environment)
        {
            continue;
        }
        let blank = entry.value.as_deref().is_none_or(|v| v.trim().is_empty());
        if declared.secret && blank {
            continue;
        }
        let value = match entry.value.as_deref() {
            None => None,
            Some(raw) if raw.trim().is_empty() => None,
            Some(raw) => Some(validate(declared, raw)?),
        };
        values.push((declared.key, value));
    }
    Ok(settings.overlaid(values))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(key: &str, value: &str) -> CandidateValue {
        CandidateValue {
            key: key.to_string(),
            value: Some(value.to_string()),
        }
    }

    #[test]
    fn a_candidate_replaces_the_value_for_the_test_only() {
        let base = Settings::default();
        let next = overlay(&base, &[value("mail.host", "smtp.example.org")], "mail.")
            .expect("a valid host overlays");
        assert_eq!(next.value("mail.host"), Some("smtp.example.org"));
        assert_eq!(base.value("mail.host"), None, "the original is untouched");
    }

    #[test]
    fn a_key_outside_the_test_is_refused() {
        let refused = overlay(
            &Settings::default(),
            &[value("storage.bucket", "b")],
            "mail.",
        )
        .expect_err("a mail test does not take storage settings");
        assert!(refused.contains("`storage.bucket`"), "{refused}");
    }

    #[test]
    fn a_blank_secret_keeps_what_is_stored() {
        let stored = Settings::default().overlaid(vec![("mail.password", Some("kept".into()))]);
        let next = overlay(&stored, &[value("mail.password", "  ")], "mail.").unwrap();
        assert_eq!(next.value("mail.password"), Some("kept"));
    }

    #[test]
    fn a_value_the_save_would_refuse_is_refused_with_its_reason() {
        let refused = overlay(
            &Settings::default(),
            &[value("mail.port", "not a port")],
            "mail.",
        )
        .expect_err("a port must be a number");
        assert!(refused.contains("mail.port"), "{refused}");
    }
}
