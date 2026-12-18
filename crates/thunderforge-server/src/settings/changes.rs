//! Writing a setting, and the append-only record of having written it.
//!
//! # Why the record stores a transition and not always a value
//!
//! FR-008 wants "what it was before". FR-023 forbids ever printing a
//! credential. For a secret those are in direct conflict, and the resolution
//! is that the record captures the **transition**: the literal previous
//! address for a notice contact, and the words `set` / `not set` for an SMTP
//! password. An operator investigating a stale notice address needs the old
//! address; nobody needs the old password, and storing it doubles the number
//! of places it can leak from.
//!
//! `redacted` is stored rather than recomputed at read time, so a row stays
//! truthful if a declaration's `secret` flag is ever changed. A row that says
//! it was redacted was redacted when it was written.

use chrono::Utc;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use super::registry::{Backing, SettingDeclaration, declaration};
use super::resolver::{Resolved, Settings, encrypt, resolve_all};
use super::validate::validate;
use crate::db;
use crate::models::{InstanceSettingChange, NewInstanceSettingChange};
use crate::state::AppState;

/// Which surface a change came through. The `CHECK` constraint in the
/// migration holds the same three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeSource {
    Setup,
    Admin,
    System,
}

impl ChangeSource {
    pub fn as_db_str(self) -> &'static str {
        match self {
            ChangeSource::Setup => "setup",
            ChangeSource::Admin => "admin",
            ChangeSource::System => "system",
        }
    }
}

/// The two words a secret is ever rendered as, anywhere in this product.
const SET: &str = "set";
const NOT_SET: &str = "not set";

/// Write one setting, and record having written it.
///
/// `value: None` clears a stored value; the setting then resolves from its
/// default, and the record shows that transition. There is deliberately no
/// delete that leaves no trace — FR-008 requires the trail, so clearing leaves
/// one too.
///
/// Refused, by name and never silently, when:
///
/// - the key is not declared — an undeclared key has no validators, no
///   redaction rule and no capability, so writing one would be writing a
///   setting that opted out of all three;
/// - the environment has fixed the value (FR-009). ADR-041 records what the
///   silent no-op cost the OAuth surface: an administration screen that
///   rendered environment-sourced rows as editable, and edits that quietly did
///   not persist;
/// - the value fails the declaration's validators (FR-004). The refusal says
///   what would be right and never repeats what was submitted.
pub async fn write_setting(
    state: &AppState,
    key: &str,
    value: Option<&str>,
    actor: Option<Uuid>,
    source: ChangeSource,
) -> Result<Resolved, String> {
    let d = declaration(key)
        .ok_or_else(|| format!("`{key}` is not a setting this instance declares."))?;

    let before = resolve_all(state).await?;
    let current = before.get(d.key).cloned();

    if let Some(name) = d.env_name_in_use() {
        return Err(format!(
            "`{}` is fixed by the environment variable `{name}` and cannot be changed here. \
             Unset that variable to make the setting editable again.",
            d.key
        ));
    }

    let accepted = match value {
        Some(raw) => Some(validate(d, raw)?),
        None => None,
    };

    let previous = current.as_ref().and_then(|r| r.value.clone());
    let (previous_recorded, new_recorded) =
        recorded_values(d, previous.as_deref(), accepted.as_deref());

    match d.backing {
        Backing::Row => {
            let to_store = match (&accepted, d.secret) {
                (Some(plain), true) => Some(encrypt(state, plain)?),
                (Some(plain), false) => Some(plain.clone()),
                (None, _) => None,
            };
            persist_row(
                state,
                d.key,
                to_store,
                actor,
                NewInstanceSettingChange {
                    id: Uuid::now_v7(),
                    key: d.key.to_string(),
                    previous_value: previous_recorded,
                    new_value: new_recorded,
                    redacted: d.secret,
                    changed_by: actor,
                    changed_at: Utc::now().naive_utc(),
                    source: source.as_db_str().to_string(),
                    change_set_id: None,
                },
            )
            .await?;
        }
        Backing::ManifestFile(manifest_key) => {
            // The manifest is a file and the record is a row, so this is two
            // writes and not one transaction. The order is deliberate: the
            // value first, the record second. A record of a change that did
            // not happen is worse than a change with no record, because the
            // first is read as fact and the second is visible as a gap.
            crate::admin::update_manifest_key(
                state,
                manifest_key,
                accepted.as_deref().unwrap_or(""),
            )?;
            append_record(
                state,
                NewInstanceSettingChange {
                    id: Uuid::now_v7(),
                    key: d.key.to_string(),
                    previous_value: previous_recorded,
                    new_value: new_recorded,
                    redacted: d.secret,
                    changed_by: actor,
                    changed_at: Utc::now().naive_utc(),
                    source: source.as_db_str().to_string(),
                    change_set_id: None,
                },
            )
            .await?;
        }
        Backing::AccessPolicy => {
            // Spec 035 refused this surface outright, and the reason it gave
            // was sound: a direct row write would leave `instance_access_events`
            // with a gap, so policy changes would exist that the access log
            // never saw. But that objection is about the *path*, not about who
            // may ask. Routing the write through the same helper
            // `setInstanceAccessPolicy` uses writes the policy and its audit
            // event in one transaction either way, so the log stays complete
            // and the refusal has nothing left to protect.
            //
            // Spec 064 needs that, because "who may join" is the first
            // question the first-run wizard asks, and a question whose answer
            // cannot be stored is not a question — it was a `<select>` the
            // operator could not leave.
            let Some(chosen) = accepted.as_deref() else {
                // Clearing resolves back to the default, which is a different
                // policy from the one in force — a silent widening or
                // narrowing of who may create an account. An instance always
                // has a policy, so changing it means naming the new one.
                return Err(format!(
                    "`{}` cannot be cleared. An instance always has an access policy, so name \
                     the one it should have instead.",
                    d.key
                ));
            };
            crate::admin::update_instance_access_policy(
                state,
                actor,
                // Validated against `OneOf(ACCESS_POLICIES)` above, so this is
                // one of the three. `from_db_str` would fail shut to `closed`
                // on anything else, which is the right direction for a value
                // read back out of the database but would be the wrong way to
                // handle one being written in.
                crate::auth::instance_access::InstanceAccessPolicy::from_db_str(chosen),
            )
            .await?;
            // The access log records the policy change; this records the
            // *setting* change, so the settings history has no hole where one
            // declaration is concerned. Two logs, two questions: who may join
            // and when that changed, versus what this instance has been
            // configured to.
            append_record(
                state,
                NewInstanceSettingChange {
                    id: Uuid::now_v7(),
                    key: d.key.to_string(),
                    previous_value: previous_recorded,
                    new_value: new_recorded,
                    redacted: d.secret,
                    changed_by: actor,
                    changed_at: Utc::now().naive_utc(),
                    source: source.as_db_str().to_string(),
                    change_set_id: None,
                },
            )
            .await?;
        }
    }

    let after = resolve_all(state).await?;
    after_write(&after, [d.key]);
    after
        .get(d.key)
        .cloned()
        .ok_or_else(|| format!("`{}` did not resolve after being written.", d.key))
}

/// What a write sets in motion in this process, once the rows are in.
///
/// Today one thing: the telemetry gate follows `telemetry.enabled` at once for
/// the replica that took the write (spec 115, ADR-124); other replicas follow
/// within a minute.
pub(super) fn after_write<'a>(after: &Settings, keys: impl IntoIterator<Item = &'a str>) {
    if keys
        .into_iter()
        .any(|k| k == crate::telemetry::gate::SWITCH_KEY)
    {
        crate::telemetry::gate::set_open(crate::telemetry::gate::switch_on(after));
    }
}

/// What the record says about a change, redacted per the declaration.
pub(super) fn recorded_values(
    d: &SettingDeclaration,
    previous: Option<&str>,
    new: Option<&str>,
) -> (Option<String>, Option<String>) {
    if d.secret {
        return (
            Some(presence(previous).to_string()),
            Some(presence(new).to_string()),
        );
    }
    (previous.map(str::to_string), new.map(str::to_string))
}

fn presence(value: Option<&str>) -> &'static str {
    match value {
        Some(v) if !v.trim().is_empty() => SET,
        _ => NOT_SET,
    }
}

async fn persist_row(
    state: &AppState,
    key: &'static str,
    to_store: Option<String>,
    actor: Option<Uuid>,
    record: NewInstanceSettingChange,
) -> Result<(), String> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;
    write_row_and_record(&mut conn, key, to_store, actor, record)
        .await
        .map_err(|_| "Failed to write the instance setting".to_string())
}

/// The setting's row and its change record, in one transaction: the log
/// never says a value changed that did not, nor misses one that did.
async fn write_row_and_record(
    conn: &mut PgConnection,
    key: &str,
    to_store: Option<String>,
    actor: Option<Uuid>,
    record: NewInstanceSettingChange,
) -> Result<(), sqlx::Error> {
    let mut tx = conn.begin().await?;
    let now = Utc::now().naive_utc();
    match to_store {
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
    insert_change(&mut tx, &record).await?;
    tx.commit().await
}

pub(super) async fn insert_change(
    conn: &mut PgConnection,
    record: &NewInstanceSettingChange,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO instance_setting_changes
            (id, key, previous_value, new_value, redacted, changed_by, changed_at, source,
             change_set_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        record.id,
        record.key,
        record.previous_value,
        record.new_value,
        record.redacted,
        record.changed_by,
        record.changed_at,
        record.source,
        record.change_set_id,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

async fn append_record(state: &AppState, record: NewInstanceSettingChange) -> Result<(), String> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;
    insert_change(&mut conn, &record)
        .await
        .map_err(|_| "Failed to record the setting change".to_string())
}

/// What happened to one setting, newest first.
pub async fn history(
    state: &AppState,
    key: &str,
    limit: i64,
) -> Result<Vec<InstanceSettingChange>, String> {
    let mut conn = db::acquire(&state.pg)
        .await
        .map_err(|_| "Failed to get DB connection".to_string())?;
    sqlx::query_as!(
        InstanceSettingChange,
        "SELECT id, key, previous_value, new_value, redacted, changed_by, changed_at, source,
                change_set_id
         FROM instance_setting_changes
         WHERE key = $1
         ORDER BY changed_at DESC
         LIMIT $2",
        key,
        limit.clamp(1, 200),
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| "Failed to load the setting's history".to_string())
}

/// Every setting an operator has actually configured, for the surfaces that
/// want to show the instance's own answers rather than all thirty-two.
pub fn configured_keys(settings: &Settings) -> Vec<&'static str> {
    settings
        .all()
        .filter(|r| r.source == super::resolver::Source::Instance)
        .map(|r| r.key)
        .collect()
}

/// The lock these tests hold is `settings::test_env`'s, and it is held across
/// `await` deliberately: it exists to stop a test that sets an environment
/// variable and a test that writes the matching row from running at the same
/// time, and both of those are async. Nothing outside a `#[cfg(test)]` module
/// ever takes it, and each test runs on its own current-thread runtime, so
/// there is no task to starve and nothing to deadlock against.
#[cfg(test)]
#[allow(clippy::await_holding_lock)]
mod tests {
    use super::*;
    use crate::settings::registry::declarations;
    use crate::settings::resolver::Source;
    use crate::settings::test_env::lock;
    use crate::test_support::pg::{insert_test_user, test_db};
    use crate::test_support::test_app_state;

    /// Every test here writes real rows, so each one clears the keys it
    /// touches first. There is no per-test database.
    async fn clear(state: &AppState, keys: &[&str]) {
        let keys: Vec<String> = keys.iter().map(|k| (*k).to_owned()).collect();
        sqlx::query!("DELETE FROM instance_settings WHERE key = ANY($1)", &keys)
            .execute(&state.pg)
            .await
            .expect("cleared");
        sqlx::query!(
            "DELETE FROM instance_setting_changes WHERE key = ANY($1)",
            &keys
        )
        .execute(&state.pg)
        .await
        .expect("cleared");
    }

    #[tokio::test]
    async fn a_change_records_who_when_and_what_it_was_before() {
        let _guard = lock();
        let state = test_app_state();
        clear(&state, &["notice.contact_email"]).await;
        let actor = insert_test_user(&mut test_db());

        write_setting(
            &state,
            "notice.contact_email",
            Some("first@realdomain.org"),
            Some(actor),
            ChangeSource::Setup,
        )
        .await
        .expect("first write");
        write_setting(
            &state,
            "notice.contact_email",
            Some("second@realdomain.org"),
            Some(actor),
            ChangeSource::Admin,
        )
        .await
        .expect("second write");

        let history = history(&state, "notice.contact_email", 10)
            .await
            .expect("history");
        assert_eq!(history.len(), 2);
        let newest = &history[0];
        assert_eq!(
            newest.previous_value.as_deref(),
            Some("first@realdomain.org")
        );
        assert_eq!(newest.new_value.as_deref(), Some("second@realdomain.org"));
        assert_eq!(newest.changed_by, Some(actor));
        assert_eq!(newest.source, "admin");
        assert!(!newest.redacted);

        clear(&state, &["notice.contact_email"]).await;
    }

    /// FR-008 against FR-023. The record must be useful and must not be a
    /// second copy of the credential.
    #[tokio::test]
    async fn a_secret_records_the_transition_and_neither_value() {
        let _guard = lock();
        let state = test_app_state();
        clear(&state, &["mail.password"]).await;

        write_setting(
            &state,
            "mail.password",
            Some("first-password"),
            None,
            ChangeSource::Admin,
        )
        .await
        .expect("first write");
        write_setting(
            &state,
            "mail.password",
            Some("second-password"),
            None,
            ChangeSource::Admin,
        )
        .await
        .expect("second write");

        let history = history(&state, "mail.password", 10).await.expect("history");
        assert_eq!(history.len(), 2);
        for row in &history {
            assert!(row.redacted, "a secret's record must say it is redacted");
            for value in [&row.previous_value, &row.new_value] {
                let rendered = value.as_deref().unwrap_or_default();
                assert!(
                    rendered == "set" || rendered == "not set",
                    "a secret rendered as `{rendered}`"
                );
            }
        }
        assert_eq!(history[1].previous_value.as_deref(), Some("not set"));
        assert_eq!(history[0].previous_value.as_deref(), Some("set"));

        clear(&state, &["mail.password"]).await;
    }

    /// A secret is stored as ciphertext and read back through `crypto.rs`. If
    /// the plaintext were ever in the row, every read surface's redaction
    /// would be the only thing standing between it and a `SELECT`.
    #[tokio::test]
    async fn a_secret_is_stored_encrypted_and_reads_back() {
        let _guard = lock();
        let state = test_app_state();
        clear(&state, &["mail.password"]).await;

        write_setting(
            &state,
            "mail.password",
            Some("hunter2"),
            None,
            ChangeSource::Admin,
        )
        .await
        .expect("write");

        let stored =
            sqlx::query_scalar!("SELECT value FROM instance_settings WHERE key = 'mail.password'")
                .fetch_one(&state.pg)
                .await
                .expect("row");
        assert!(stored.starts_with("v1."), "not the crypto.rs format");
        assert!(!stored.contains("hunter2"));

        let resolved = resolve_all(&state).await.expect("resolves");
        assert_eq!(resolved.value("mail.password"), Some("hunter2"));

        clear(&state, &["mail.password"]).await;
    }

    /// FR-007: the next request sees it, with no restart. The resolver reads
    /// per request precisely so this is true.
    #[tokio::test]
    async fn a_changed_setting_is_visible_to_the_next_read() {
        let _guard = lock();
        let state = test_app_state();
        clear(&state, &["operator.name"]).await;

        assert!(
            !resolve_all(&state)
                .await
                .expect("resolves")
                .is_set("operator.name")
        );
        write_setting(
            &state,
            "operator.name",
            Some("The Thunder Collective"),
            None,
            ChangeSource::Admin,
        )
        .await
        .expect("write");

        let after = resolve_all(&state).await.expect("resolves");
        assert_eq!(after.value("operator.name"), Some("The Thunder Collective"));
        assert_eq!(after.get("operator.name").unwrap().source, Source::Instance);

        clear(&state, &["operator.name"]).await;
    }

    /// Clearing leaves a trail, and the setting falls back to its default.
    #[tokio::test]
    async fn clearing_a_value_is_a_recorded_change_and_not_a_delete() {
        let _guard = lock();
        let state = test_app_state();
        clear(&state, &["mail.from_name"]).await;

        write_setting(
            &state,
            "mail.from_name",
            Some("ThunderForge"),
            None,
            ChangeSource::Admin,
        )
        .await
        .expect("write");
        let cleared = write_setting(&state, "mail.from_name", None, None, ChangeSource::Admin)
            .await
            .expect("clear");

        assert_eq!(cleared.source, Source::Default);
        let history = history(&state, "mail.from_name", 10)
            .await
            .expect("history");
        assert_eq!(history[0].previous_value.as_deref(), Some("ThunderForge"));
        assert_eq!(history[0].new_value, None);

        clear(&state, &["mail.from_name"]).await;
    }

    /// FR-004 refuses before anything is written, so a rejected value leaves
    /// no row and no record of itself.
    #[tokio::test]
    async fn a_refused_value_is_not_written_and_not_recorded() {
        let _guard = lock();
        let state = test_app_state();
        clear(&state, &["operator.contact_email"]).await;

        let refusal = write_setting(
            &state,
            "operator.contact_email",
            Some("nobody@thunderforge.local"),
            None,
            ChangeSource::Admin,
        )
        .await
        .expect_err("refused");
        assert!(refusal.contains("reserved"));
        assert!(!refusal.contains("nobody@thunderforge.local"));

        assert!(
            history(&state, "operator.contact_email", 10)
                .await
                .expect("history")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn an_undeclared_key_cannot_be_written() {
        let _guard = lock();
        let state = test_app_state();
        let refusal = write_setting(
            &state,
            "operator.shoe_size",
            Some("11"),
            None,
            ChangeSource::Admin,
        )
        .await
        .expect_err("refused");
        assert!(refusal.contains("does not declare") || refusal.contains("declares"));
    }

    /// Spec 035 refused this surface to keep `instance_access_events` whole.
    /// Spec 064 needs the wizard to ask the question, so the write routes
    /// through the audited helper instead of being refused — and this asserts
    /// the thing that refusal was protecting: **the access log sees it.**
    ///
    /// Written with `actor: None` deliberately. That is how the first-run
    /// wizard writes — authenticated by the bootstrap admin code, nobody
    /// signed in — so an unattributed write is the case that has to work.
    #[tokio::test]
    async fn writing_the_access_policy_here_still_reaches_the_access_log() {
        let _guard = lock();
        let state = test_app_state();

        let resolved = write_setting(
            &state,
            "instance.access_policy",
            Some("open"),
            None,
            ChangeSource::Setup,
        )
        .await
        .expect("the wizard may set the policy it asks about");
        assert_eq!(resolved.value.as_deref(), Some("open"));

        let events = sqlx::query_scalar!(
            "SELECT new_policy FROM instance_access_events WHERE event_type = 'policy_changed'"
        )
        .fetch_all(&state.pg)
        .await
        .expect("the access events load");
        assert!(
            events.iter().any(|p| p.as_deref() == Some("open")),
            "a policy change written through the settings surface must appear in the \
             access log; found {events:?}",
        );
    }

    /// The instance always has an access policy, so there is no such thing as
    /// clearing it — the default it would fall back to is a different policy
    /// from the one in force, which would widen or narrow who may join
    /// silently.
    #[tokio::test]
    async fn the_access_policy_cannot_be_cleared() {
        let _guard = lock();
        let state = test_app_state();
        let refusal = write_setting(
            &state,
            "instance.access_policy",
            None,
            None,
            ChangeSource::Admin,
        )
        .await
        .expect_err("refused");
        assert!(refusal.contains("cannot be cleared"), "{refusal}");
    }

    /// Spec 040 T022 / FR-009, and ADR-041's lesson stated as a test.
    ///
    /// The failure this is written against is not "the write succeeded" — it
    /// is the write **silently doing nothing**, which is what the OAuth
    /// surface did before ADR-041: rows sourced from the environment were
    /// rendered as editable, the save reported success, and the value never
    /// changed. So this asserts three things and the third is the one that
    /// matters: it is refused, the refusal names the variable, and the stored
    /// row is untouched.
    ///
    /// Every declaration with an environment name is covered rather than one
    /// chosen example. A rule that holds for `operator.name` and not for
    /// `mail.port` is not a rule.
    #[test]
    fn a_write_to_an_environment_fixed_key_is_refused_and_names_the_variable() {
        let state = test_app_state();

        for d in declarations() {
            let Some(name) = d.env_var else { continue };
            let mut vars: Vec<(&str, Option<&str>)> = vec![(name, Some("from-the-environment"))];
            vars.extend(d.env_aliases.iter().map(|alias| (*alias, None)));

            crate::settings::test_env::thread_env(&vars, || {
                let stored_before = stored_row(&state, d.key);

                let refusal = block_on(write_setting(
                    &state,
                    d.key,
                    Some("a value an operator typed"),
                    None,
                    ChangeSource::Admin,
                ))
                .expect_err("an environment-fixed key must refuse a write");

                assert!(
                    refusal.contains(name),
                    "refusing `{}` did not name `{name}`: {refusal}",
                    d.key
                );
                assert_eq!(
                    stored_row(&state, d.key),
                    stored_before,
                    "`{}` was written despite being refused",
                    d.key
                );
            });
        }
    }

    /// The stored row for a key, or `None`. Read directly rather than through
    /// the resolver, because the resolver would answer with the environment's
    /// value and hide exactly what this is checking.
    fn stored_row(_state: &AppState, key: &str) -> Option<String> {
        let key = key.to_owned();
        crate::test_support::db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!("SELECT value FROM instance_settings WHERE key = $1", key)
                    .fetch_optional(c)
                    .await
                    .expect("read")
            })
        })
    }

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(f)
    }
}
