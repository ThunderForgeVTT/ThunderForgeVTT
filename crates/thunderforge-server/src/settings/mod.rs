//! Spec 040 / ADR-088, ADR-091: what this instance is configured to be, and
//! the one rule that decides where each value came from.
//!
//! # The shape of it
//!
//! - [`registry`] — the declaration list. A setting exists because a
//!   declaration exists. Nothing else creates one.
//! - [`resolver`] — **the environment beats the instance's own store beats the
//!   declared default**, for every declared setting, resolved per request so a
//!   change takes effect with no restart.
//! - [`validate`] — FR-004's refusal rules: blank, unreachable domains, and
//!   the placeholders this product itself ships.
//! - [`changes`] — the write path and the append-only record of having
//!   written. For a secret the record holds the transition, never the value.
//! - [`graphql`] — the administrator's surface over all of it.
//!
//! Readiness — what this instance cannot do, and what to set — is derived from
//! the same declaration list and lives in [`crate::readiness`].
//!
//! # Why five settings mechanisms became one
//!
//! Before this, an instance's configuration was a JSON file on disk (the realm
//! manifest), a singleton table (the access policy), rows with a
//! `config_source` column (OAuth providers), the environment read per use
//! (lore sync's application), and `Config::from_env()` read once at startup.
//! Three storage media, three read cadences, two precedence mechanisms, and
//! nowhere an operator could see the whole of it.
//!
//! This does not migrate any of them. The manifest is still a file, the access
//! policy is still spec 035's table and its own audit trail, and OAuth keeps
//! ADR-041's startup materialisation. What is new is that all of them are
//! *declared*, resolve by one rule, and report a source in one vocabulary —
//! and that everything this feature adds is a row in `instance_settings`
//! rather than a sixth mechanism.

pub mod apply;
pub mod candidate;
pub mod changes;
pub mod feature_cards;
pub mod feature_graphql;
pub mod features;
pub mod graphql;
pub mod registry;
pub mod resolver;
pub mod sections;
pub mod validate;

/// The migration's own test: `up` → `down` → `up` leaves the schema clean.
/// Kept beside the module whose migration it is, rather than in a test-only
/// directory nobody reads when they edit the SQL.
#[cfg(test)]
#[path = "settings_migration_tests.rs"]
mod settings_migration_tests;

pub use features::flag_on;
pub use registry::{Backing, Capability, Kind, Requirement, SettingDeclaration, declarations};
pub use resolver::{Resolved, Settings, Source, resolve, resolve_all};

/// One lock, for every test in this feature that touches process-global state.
///
/// The environment is process-global and `cargo test` is threaded, and so is
/// the settings row-set: a test that sets `THUNDERFORGE_OPERATOR_NAME` and a
/// test that writes the `operator.name` row are in each other's way, in both
/// directions. Serialising them behind one lock is the difference between a
/// suite that passes alone and fails together and one that means something.
///
/// `repo_host_tests.rs` keeps a lock of its own for the first half of this
/// reason; this is that helper, shared across the four modules that need it.
#[cfg(test)]
pub(crate) mod test_env {
    use std::sync::{Mutex, MutexGuard};

    static LOCK: Mutex<()> = Mutex::new(());

    /// Hold this for the length of a test that writes settings rows.
    ///
    /// `.env` is loaded before the lock is handed out, so a variable a holder
    /// removes cannot be put back by another test's first read of the file
    /// (`test_support::load_dotenv` has the history).
    pub fn lock() -> MutexGuard<'static, ()> {
        crate::test_support::load_dotenv();
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Take some settings **rows** away for the length of a test, and put them
    /// back afterwards.
    ///
    /// # Why this is needed as well as `temp_env`
    ///
    /// Because a declaration resolves from the environment *or* from a row, and
    /// clearing only the environment leaves whatever is in the table. That is
    /// exactly what happened when spec 039's T005 seeded a notice contact into
    /// the shared development database: three spec-040 tests that assert "an
    /// instance with no notice contact refuses to publish" could no longer
    /// create the condition they were about, and failed with the gate wide open.
    ///
    /// The lesson is the one `instance_access`'s `PolicyGuard` learned the same
    /// evening: **a test that depends on global state has to establish it**, not
    /// assume the database was empty. Nothing else in the tree may assume the
    /// absence of a row.
    ///
    /// The caller must already hold [`lock`] — this takes no lock of its own,
    /// because its callers are async and hold theirs across an `.await`.
    pub struct AbsentRows {
        previous: Vec<(String, String)>,
    }

    /// Remove the rows for `keys`, remembering what they held.
    pub fn without_rows(_state: &crate::state::AppState, keys: &[&str]) -> AbsentRows {
        let owned: Vec<String> = keys.iter().map(|k| (*k).to_string()).collect();
        let previous = crate::test_support::db_sync(move |c| {
            Box::pin(async move {
                let rows = sqlx::query!(
                    "DELETE FROM instance_settings WHERE key = ANY($1) RETURNING key, value",
                    &owned,
                )
                .fetch_all(c)
                .await
                .expect("clear the settings rows");
                rows.into_iter().map(|r| (r.key, r.value)).collect()
            })
        });
        AbsentRows { previous }
    }

    impl Drop for AbsentRows {
        fn drop(&mut self) {
            let previous = std::mem::take(&mut self.previous);
            // Best-effort: a test that has already failed must not be reported
            // as a panic in its own cleanup.
            let _ = std::panic::catch_unwind(move || {
                crate::test_support::db_sync(move |c| {
                    Box::pin(async move {
                        for (key, value) in previous {
                            let _ = sqlx::query!(
                                "INSERT INTO instance_settings (key, value) VALUES ($1, $2)
                                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
                                key,
                                value,
                            )
                            .execute(&mut *c)
                            .await;
                        }
                    })
                })
            });
        }
    }

    thread_local! {
        static THREAD_ENV: std::cell::RefCell<Option<Vec<(String, Option<String>)>>> =
            const { std::cell::RefCell::new(None) };
    }

    /// What [`thread_env`] says `name` is on this thread: `Some(None)` for a
    /// variable it unset, `None` when it says nothing about `name`. A name
    /// given twice takes its last value, as it would set in order.
    pub fn thread_override(name: &str) -> Option<Option<String>> {
        THREAD_ENV.with(|vars| {
            vars.borrow()
                .as_ref()?
                .iter()
                .rev()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        })
    }

    /// [`thread_env`] for an async test on a current-thread runtime: the
    /// variables hold on this thread until the returned value is dropped.
    /// Takes no lock (it writes no rows and touches no process variable), so
    /// it may be held across an await.
    pub fn thread_env_scope(vars: &[(&str, Option<&str>)]) -> impl Drop {
        let owned = vars
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.map(str::to_string)))
            .collect();
        THREAD_ENV.with(|slot| *slot.borrow_mut() = Some(owned));
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                THREAD_ENV.with(|slot| *slot.borrow_mut() = None);
            }
        }
        Clear
    }

    /// Like [`temp_env`], but the variables are seen only by
    /// `registry::read_env` **on this thread**; the process environment is
    /// never touched.
    ///
    /// For tests that set or clear every declared variable at once. Through
    /// the process environment, that changed `RUSTFS_ENDPOINT` under every
    /// storage test running beside them, and an upload went to one object
    /// store while the read-back went to another. Resolution here runs on a
    /// current-thread runtime, so the thread is the test. The lock is still
    /// taken, for the settings rows a caller may clear.
    pub fn thread_env(vars: &[(&str, Option<&str>)], body: impl FnOnce()) {
        let _guard = lock();
        let owned = vars
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.map(str::to_string)))
            .collect();
        THREAD_ENV.with(|slot| *slot.borrow_mut() = Some(owned));
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                THREAD_ENV.with(|slot| *slot.borrow_mut() = None);
            }
        }
        let _clear = Clear;
        body();
    }

    /// Set some variables, run, restore — with the same lock held.
    pub fn temp_env(vars: &[(&str, Option<&str>)], body: impl FnOnce()) {
        let _guard = lock();

        let previous: Vec<(String, Option<String>)> = vars
            .iter()
            .map(|(k, _)| ((*k).to_string(), std::env::var(k).ok()))
            .collect();
        for (k, v) in vars {
            // SAFETY: serialised by the lock above; nothing in this binary
            // reads these variables outside a helper that takes it.
            unsafe {
                match v {
                    Some(value) => std::env::set_var(k, value),
                    None => std::env::remove_var(k),
                }
            }
        }

        body();

        for (k, v) in previous {
            unsafe {
                match v {
                    Some(value) => std::env::set_var(&k, value),
                    None => std::env::remove_var(&k),
                }
            }
        }
    }
}
