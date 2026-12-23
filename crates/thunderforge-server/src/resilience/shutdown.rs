//! Spec 127 US7 (research R5): starting before the database is up, and
//! stopping without leaving clients hanging.
//!
//! - [`ShutdownToken`]: one per process ([`ShutdownToken::global`]),
//!   cancelled by the signal. Sockets close with 1012 on it, the supervisor
//!   stops its loops, and the startup wait gives up at once.
//! - [`wait_for_database`]: before migrating, try the database with backoff
//!   (0.5 s doubling to 5 s) for up to `THUNDERFORGE_DB_STARTUP_WAIT_SECS`
//!   (60 s), logging each failed attempt; past the window, the last error.

use std::fmt;
use std::future::Future;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

/// Cancelled once, seen by every clone.
#[derive(Clone, Debug)]
pub struct ShutdownToken(Arc<watch::Sender<bool>>);

impl Default for ShutdownToken {
    fn default() -> Self {
        Self::new()
    }
}

static GLOBAL: LazyLock<ShutdownToken> = LazyLock::new(ShutdownToken::new);

impl ShutdownToken {
    pub fn new() -> Self {
        Self(Arc::new(watch::channel(false).0))
    }

    /// The process's token: what the signal handler cancels.
    pub fn global() -> &'static ShutdownToken {
        &GLOBAL
    }

    pub fn cancel(&self) {
        // `send_replace`, not `send`: `send` changes nothing while no one
        // is subscribed, and a token nobody awaits yet must still read as
        // cancelled.
        self.0.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    /// Resolves once the token is cancelled (at once if it already is).
    pub async fn cancelled(&self) {
        let mut rx = self.0.subscribe();
        let _ = rx.wait_for(|cancelled| *cancelled).await;
    }
}

/// Why the wait ended without a database.
#[derive(Debug)]
pub enum WaitError<E> {
    /// The window passed; the last attempt's error.
    TimedOut(E),
    /// Shutdown was asked for during the wait.
    Cancelled,
}

impl<E: fmt::Display> fmt::Display for WaitError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TimedOut(e) => write!(f, "the database did not answer in time: {e}"),
            Self::Cancelled => write!(f, "shutdown was asked for while waiting for the database"),
        }
    }
}

/// `THUNDERFORGE_DB_STARTUP_WAIT_SECS`, default 60.
pub fn startup_wait_from(lookup: impl Fn(&str) -> Option<String>) -> Duration {
    Duration::from_secs(
        lookup("THUNDERFORGE_DB_STARTUP_WAIT_SECS")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(60),
    )
}

/// The window from the environment.
pub fn startup_wait() -> Duration {
    startup_wait_from(|name| std::env::var(name).ok())
}

const FIRST_BACKOFF: Duration = Duration::from_millis(500);
const MAX_BACKOFF: Duration = Duration::from_secs(5);

/// Try `connect` until it succeeds, `window` passes, or `token` is
/// cancelled.
///
/// # Errors
///
/// [`WaitError::TimedOut`] with the last error, or
/// [`WaitError::Cancelled`].
pub async fn wait_for_database<F, Fut, T, E>(
    window: Duration,
    token: &ShutdownToken,
    mut connect: F,
) -> Result<T, WaitError<E>>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
    E: fmt::Display,
{
    let deadline = Instant::now() + window;
    let mut backoff = FIRST_BACKOFF;
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        let tried = tokio::select! {
            result = connect() => result,
            () = token.cancelled() => return Err(WaitError::Cancelled),
        };
        let error = match tried {
            Ok(value) => {
                if attempt > 1 {
                    tracing::info!(attempt, "the database answered");
                }
                return Ok(value);
            }
            Err(error) => error,
        };
        let now = Instant::now();
        if now >= deadline {
            return Err(WaitError::TimedOut(error));
        }
        // Both: this runs before the log subscriber is installed.
        tracing::warn!(
            attempt,
            "waiting for the database (attempt {attempt}): {error}"
        );
        eprintln!("[Server] waiting for the database (attempt {attempt}): {error}");
        let pause = backoff.min(deadline - now);
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = token.cancelled() => return Err(WaitError::Cancelled),
        }
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}
