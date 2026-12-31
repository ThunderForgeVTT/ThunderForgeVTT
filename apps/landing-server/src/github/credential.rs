//! What the requests to GitHub carry, and keeping it valid (research R7).

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use thunderforge_repo_host::RepositoryCredential;
use thunderforge_repo_host::token::remaining_useful_secs;
use tokio::sync::{Notify, watch};
use tokio::time::sleep;

use super::app_login::{Problem, unix_now};
use crate::config::{GithubLogin, Secret};
use crate::metrics::Kind;

/// A token is replaced this long before it expires.
const EARLY: Duration = Duration::from_mins(5);
/// The least time between two sign-ins, whatever asks for them: a failure, a
/// 401, or a token that expires at once.
const BETWEEN: Duration = Duration::from_mins(1);

enum Held {
    App(Mutex<Option<RepositoryCredential>>),
    Token(Secret),
    None,
}

pub struct Credential {
    held: Held,
    refused: Notify,
    /// False until the first sign-in has ended, well or not.
    tried: watch::Sender<bool>,
    now: fn() -> u64,
}

impl Credential {
    pub fn new(login: &GithubLogin) -> Self {
        Self {
            held: match login {
                GithubLogin::App { .. } => Held::App(Mutex::default()),
                GithubLogin::Token(token) => Held::Token(token.clone()),
                GithubLogin::None => Held::None,
            },
            refused: Notify::new(),
            tried: watch::Sender::new(!matches!(login, GithubLogin::App { .. })),
            now: unix_now,
        }
    }

    /// The token to send, if there is one that still works.
    pub fn token(&self) -> Option<String> {
        match &self.held {
            Held::App(held) => held
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .filter(|held| !held.is_expired_at((self.now)()))
                .map(|held| held.token().to_string()),
            Held::Token(token) => Some(token.expose().to_string()),
            Held::None => None,
        }
    }

    /// What [`Self::token`] would give now. An App whose token has expired, or
    /// that never signed in, is `none`.
    pub fn in_use(&self) -> Kind {
        match &self.held {
            Held::App(_) if self.token().is_some() => Kind::App,
            Held::Token(_) => Kind::Token,
            Held::App(_) | Held::None => Kind::None,
        }
    }

    /// Waits for the first sign-in to end. Without this, a visitor in the first
    /// second would be refused, and the refusal remembered for a minute.
    pub async fn tried(&self) {
        let _ = self.tried.subscribe().wait_for(|tried| *tried).await;
    }

    /// GitHub answered 401 to our token: asks for an early new one.
    pub fn was_refused(&self) {
        self.refused.notify_one();
    }

    /// Signs in now, and again before each token expires. The old token stays
    /// in use until there is a new one.
    pub async fn keep_fresh<F>(&self, sign_in: impl Fn() -> F)
    where
        F: Future<Output = Result<RepositoryCredential, Problem>> + Send + 'static,
    {
        let Held::App(held) = &self.held else { return };
        loop {
            // In a task of its own: a panic must not end the renewals.
            let outcome = tokio::spawn(sign_in())
                .await
                .unwrap_or(Err(Problem::Panicked));
            let next = match outcome {
                Ok(new) => {
                    let next = remaining_useful_secs(&new, (self.now)(), EARLY.as_secs());
                    *held.lock().unwrap_or_else(PoisonError::into_inner) = Some(new);
                    tracing::info!("signed in to GitHub as the App");
                    Duration::from_secs(next)
                }
                Err(problem) => {
                    tracing::warn!(%problem, "no new GitHub token; trying again in a minute");
                    BETWEEN
                }
            };
            self.tried.send_replace(true);
            sleep(BETWEEN).await;
            tokio::select! {
                () = sleep(next.saturating_sub(BETWEEN)) => {}
                () = self.refused.notified() => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use tokio::time::Instant;

    const HOUR: u64 = 3600;

    thread_local! {
        static STARTED: Instant = Instant::now();
    }

    /// The wall clock, moving with tokio's paused one.
    fn test_now() -> u64 {
        1_800_000_000 + STARTED.with(Instant::elapsed).as_secs()
    }

    struct Signing {
        credential: Arc<Credential>,
        times: Arc<AtomicU64>,
        fails: Arc<AtomicBool>,
    }

    /// Each sign-in gives `token-1`, `token-2` and so on, for an hour.
    fn signing_in() -> Signing {
        test_now();
        let mut credential = Credential::new(&GithubLogin::App {
            client_id: "id".into(),
            private_key_base64: Secret::new("key"),
        });
        credential.now = test_now;
        let signing = Signing {
            credential: Arc::new(credential),
            times: Arc::default(),
            fails: Arc::default(),
        };
        let credential = Arc::clone(&signing.credential);
        let (times, fails) = (signing.times.clone(), signing.fails.clone());
        tokio::spawn(async move {
            credential
                .keep_fresh(move || {
                    let n = times.fetch_add(1, Ordering::SeqCst) + 1;
                    let fails = fails.load(Ordering::SeqCst);
                    async move {
                        assert!(!fails || n.is_multiple_of(2), "on purpose");
                        if fails {
                            return Err(Problem::NoAnswer);
                        }
                        let expires = test_now() + HOUR;
                        Ok(RepositoryCredential::new(format!("token-{n}"), expires).unwrap())
                    }
                })
                .await;
        });
        signing
    }

    impl Signing {
        async fn after(&self, seconds: u64) -> (u64, Option<String>) {
            sleep(Duration::from_secs(seconds)).await;
            (self.times.load(Ordering::SeqCst), self.credential.token())
        }
    }

    fn some(token: &str) -> Option<String> {
        Some(token.to_string())
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_is_replaced_five_minutes_before_it_expires() {
        let signing = signing_in();
        assert_eq!(signing.credential.token(), None);
        assert_eq!(signing.after(1).await, (1, some("token-1")));
        assert_eq!(signing.after(55 * 60 - 2).await, (1, some("token-1")));
        assert_eq!(signing.after(2).await, (2, some("token-2")));
    }

    /// Every other attempt panics, which must be no worse than failing.
    #[tokio::test(start_paused = true)]
    async fn while_renewal_fails_the_old_token_is_used_until_it_expires() {
        let signing = signing_in();
        signing.after(1).await;
        signing.fails.store(true, Ordering::SeqCst);
        let (times, token) = signing.after(HOUR - 3).await;
        assert_eq!(token, some("token-1"));
        assert_eq!(times, 6, "once a minute since the fifty-fifth");
        assert_eq!(signing.credential.in_use(), Kind::App);
        assert_eq!(signing.after(3).await.1, None);
        assert_eq!(signing.credential.in_use(), Kind::None);

        signing.fails.store(false, Ordering::SeqCst);
        assert!(signing.after(60).await.1.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_token_is_replaced_early_but_once_a_minute_at_most() {
        let signing = signing_in();
        signing.after(1).await;
        for _ in 0..10 {
            signing.credential.was_refused();
        }
        assert_eq!(signing.after(50).await.0, 1);
        assert_eq!(signing.after(10).await, (2, some("token-2")));
        // The nine others asked for nothing more.
        assert_eq!(signing.after(600).await.0, 2);
        signing.credential.was_refused();
        assert_eq!(signing.after(1).await.0, 3);
    }

    #[tokio::test]
    async fn a_given_token_is_sent_as_it_is_and_none_is_none() {
        let given = Credential::new(&GithubLogin::Token(Secret::new("given")));
        assert_eq!(given.token(), some("given"));
        assert_eq!(Credential::new(&GithubLogin::None).token(), None);
        // Neither has anything to renew.
        given.keep_fresh(async || unreachable!()).await;
    }
}
