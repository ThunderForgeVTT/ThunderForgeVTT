//! The read-only GitHub window behind the star chart
//! (`contracts/github-window.md`).
//!
//! A visitor can ask for one of a fixed set of [`Key`]s and nothing else, so
//! nobody can spend our token on another request.

use std::fmt;
use std::sync::Arc;

use axum::http::StatusCode;
use url::Url;

mod app_login;
mod cache;
mod credential;
mod upstream;
mod window;

use crate::config::GithubLogin;
use crate::metrics::{Kind, Metrics, Outcome};
use cache::Cache;
use credential::Credential;
use upstream::Upstream;

pub(crate) use window::router;

const OWNER: &str = "ThunderForgeVTT";
const REPOSITORY: &str = "ThunderForgeVTT";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Repository,
    Contributors,
    Stargazers(Page),
}

/// A page of stargazers, 1 to 99. No other can be made, so no other can reach
/// GitHub.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Page(u8);

impl Page {
    /// Digits only, without a leading zero, so a page has one spelling.
    fn parse(text: &str) -> Option<Self> {
        let digits = matches!(text.len(), 1 | 2) && text.bytes().all(|b| b.is_ascii_digit());
        (digits && !text.starts_with('0'))
            .then(|| text.parse().ok().map(Self))
            .flatten()
    }
}

/// Why GitHub gave nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    /// It said no: 401, 403, 404 or 429.
    Refused(StatusCode),
    /// It failed, could not be reached, or said something else.
    Failed,
    TimedOut,
}

impl Failure {
    fn outcome(self) -> Outcome {
        match self {
            Self::Refused(_) => Outcome::Refused,
            Self::Failed => Outcome::Failed,
            Self::TimedOut => Outcome::Timeout,
        }
    }
}

/// The window, its cache and its sign-in. Clones share them.
#[derive(Clone)]
pub struct Github {
    cache: Cache,
    credential: Arc<Credential>,
}

impl fmt::Debug for Github {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Github")
    }
}

impl Github {
    /// Signs in as `login` says and keeps signed in, on the running tokio
    /// runtime. A sign-in that fails is logged and retried, and is no reason
    /// not to start: the homepage is worth more than its stars.
    ///
    /// `metrics` counts what the window asks GitHub.
    ///
    /// # Errors
    ///
    /// When no HTTPS client can be made, as in an image without certificates.
    pub fn start(api: &Url, login: GithubLogin, metrics: &Metrics) -> Result<Self, reqwest::Error> {
        let http = upstream::client()?;
        let credential = Arc::new(Credential::new(&login));
        if let GithubLogin::App {
            client_id,
            private_key_base64,
        } = login
        {
            let app = Arc::new(app_login::AppLogin::new(
                http.clone(),
                api,
                client_id,
                private_key_base64,
            ));
            let credential = Arc::clone(&credential);
            tokio::spawn(async move {
                credential
                    .keep_fresh(move || Arc::clone(&app).sign_in())
                    .await;
            });
        }
        let upstream = Arc::new(Upstream::new(http, api, Arc::clone(&credential)));
        let metrics = metrics.clone();
        Ok(Self {
            cache: Cache::new(move |key| {
                let (upstream, metrics) = (Arc::clone(&upstream), metrics.clone());
                async move {
                    let answer = upstream.fetch(key).await;
                    metrics.github_answered(match &answer {
                        Ok(_) => Outcome::Ok,
                        Err(failure) => failure.outcome(),
                    });
                    answer
                }
            }),
            credential,
        })
    }

    /// What a request to GitHub would carry now.
    pub(crate) fn credential_in_use(&self) -> Kind {
        self.credential.in_use()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_1_to_99_in_one_spelling() {
        for (text, page) in [("1", 1), ("9", 9), ("10", 10), ("99", 99)] {
            assert_eq!(Page::parse(text), Some(Page(page)));
        }
        for text in [
            "", "0", "01", "00", "100", "-1", "+1", " 1", "1 ", "1.0", "a", "1a", "%31", "١", "1&",
        ] {
            assert_eq!(Page::parse(text), None, "{text:?}");
        }
    }
}
