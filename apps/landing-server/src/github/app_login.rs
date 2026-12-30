//! Signing in as the GitHub App: an assertion signed with its key, exchanged
//! for a token that reaches this one repository and lasts an hour.
//!
//! `thunderforge-repo-host` signs and parses; only the requests are here.
// TODO(shared): scoped-installation-tokens

use std::fmt;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{StatusCode, header};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use reqwest::{Client, RequestBuilder};
use thunderforge_repo_host::github::InstallationPayload;
use thunderforge_repo_host::jwt::{DEFAULT_JWT_LIFETIME_SECS, sign_app_jwt};
use thunderforge_repo_host::token::parse_exchange_response;
use thunderforge_repo_host::{RepositoryCredential, UnixSeconds};
use url::Url;

use super::upstream::{address, read, with_our_headers};
use super::{OWNER, REPOSITORY};
use crate::config::Secret;

/// Contents write is the least that GitHub lists stargazers to. We only read.
const SCOPE: &str =
    r#"{"repositories":["ThunderForgeVTT"],"permissions":{"metadata":"read","contents":"write"}}"#;

/// Why there is no new token. The texts are fixed: what a library or GitHub
/// said could hold a part of the key or of a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    KeyNotBase64,
    KeyUnusable,
    NoAnswer,
    NoInstallation(StatusCode),
    NoToken(StatusCode),
    Unreadable,
    Panicked,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::KeyNotBase64 => {
                f.write_str("LANDING_GITHUB_APP_PRIVATE_KEY_BASE64 is not base64")
            }
            Problem::KeyUnusable => {
                f.write_str("LANDING_GITHUB_APP_PRIVATE_KEY_BASE64 is not an RSA key in PEM")
            }
            Problem::NoAnswer => f.write_str("GitHub did not answer"),
            Problem::NoInstallation(status) => write!(
                f,
                "GitHub answered {} when asked where the App is installed on {OWNER}/{REPOSITORY}",
                status.as_u16()
            ),
            Problem::NoToken(status) => write!(
                f,
                "GitHub answered {} when asked for a token",
                status.as_u16()
            ),
            Problem::Unreadable => f.write_str("GitHub's answer could not be read"),
            Problem::Panicked => f.write_str("signing in panicked"),
        }
    }
}

pub fn unix_now() -> UnixSeconds {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

pub struct AppLogin {
    http: Client,
    api: Url,
    client_id: String,
    private_key_base64: Secret,
}

impl AppLogin {
    pub fn new(http: Client, api: &Url, client_id: String, private_key_base64: Secret) -> Self {
        Self {
            http,
            api: api.clone(),
            client_id,
            private_key_base64,
        }
    }

    pub async fn sign_in(self: Arc<Self>) -> Result<RepositoryCredential, Problem> {
        let assertion = self.assertion(unix_now())?;

        let installation = format!("/repos/{OWNER}/{REPOSITORY}/installation");
        let found = self
            .ask(
                self.http.get(address(&self.api, &installation)),
                &assertion,
                Problem::NoInstallation,
            )
            .await?;
        let found: InstallationPayload =
            serde_json::from_slice(&found).map_err(|_| Problem::Unreadable)?;

        let tokens = format!("/app/installations/{}/access_tokens", found.id);
        let request = self
            .http
            .post(address(&self.api, &tokens))
            .header(header::CONTENT_TYPE, "application/json")
            .body(SCOPE);
        let made = self.ask(request, &assertion, Problem::NoToken).await?;
        let made = std::str::from_utf8(&made).map_err(|_| Problem::Unreadable)?;
        parse_exchange_response(made).map_err(|_| Problem::Unreadable)
    }

    fn assertion(&self, now: UnixSeconds) -> Result<String, Problem> {
        // `base64` wraps its output, and a wrapped value is a usual one.
        let mut encoded = self.private_key_base64.expose().to_string();
        encoded.retain(|c| !c.is_ascii_whitespace());
        let pem = BASE64_STANDARD
            .decode(encoded)
            .map_err(|_| Problem::KeyNotBase64)?;
        sign_app_jwt(&pem, &self.client_id, now, DEFAULT_JWT_LIFETIME_SECS)
            .map_err(|_| Problem::KeyUnusable)
    }

    async fn ask(
        &self,
        request: RequestBuilder,
        assertion: &str,
        refused: fn(StatusCode) -> Problem,
    ) -> Result<axum::body::Bytes, Problem> {
        let response = with_our_headers(request, Some(assertion))
            .send()
            .await
            .map_err(|_| Problem::NoAnswer)?;
        if !response.status().is_success() {
            return Err(refused(response.status()));
        }
        read(response).await.map_err(|_| Problem::NoAnswer)
    }
}
