//! The requests to GitHub (research R8): fixed addresses, our own headers, no
//! redirects, ten seconds.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::{HeaderValue, StatusCode, header};
use reqwest::{Client, RequestBuilder, Response, redirect};
use url::Url;

use super::credential::Credential;
use super::{Failure, Key, OWNER, Page, REPOSITORY};

const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// An idle connection is closed after this, so a changed address is noticed.
const IDLE_FOR: Duration = Duration::from_mins(1);
/// The longest answer read. A page of stargazers is under 200 KB.
const MOST_PER_ANSWER: usize = 2 * 1024 * 1024;

/// Following a redirect could carry the token elsewhere, and so could a proxy
/// named in the environment.
pub fn client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .timeout(ANSWER_WITHIN)
        .pool_idle_timeout(IDLE_FOR)
        .user_agent("thunderforge.dev")
        .build()
}

/// `path` on `api`, which may have a path of its own.
pub fn address(api: &Url, path: &str) -> String {
    format!("{}{path}", api.as_str().trim_end_matches('/'))
}

/// Our headers on a request. The token is marked, so that nothing that prints
/// headers prints it.
pub fn with_our_headers(request: RequestBuilder, token: Option<&str>) -> RequestBuilder {
    let request = request.header(header::ACCEPT, "application/vnd.github+json");
    match token.map(|t| HeaderValue::from_str(&format!("Bearer {t}"))) {
        Some(Ok(mut value)) => {
            value.set_sensitive(true);
            request.header(header::AUTHORIZATION, value)
        }
        _ => request,
    }
}

/// The body, unless it is longer than any answer we ask for.
pub async fn read(mut response: Response) -> Result<Bytes, Failure> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| failure(&e))? {
        if body.len() + chunk.len() > MOST_PER_ANSWER {
            return Err(Failure::Failed);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body.into())
}

pub fn failure(error: &reqwest::Error) -> Failure {
    if error.is_timeout() {
        Failure::TimedOut
    } else {
        Failure::Failed
    }
}

pub struct Upstream {
    http: Client,
    api: Url,
    credential: Arc<Credential>,
}

impl Upstream {
    pub fn new(http: Client, api: &Url, credential: Arc<Credential>) -> Self {
        Self {
            http,
            api: api.clone(),
            credential,
        }
    }

    /// Within ten seconds, waiting for the first sign-in included.
    pub async fn fetch(self: Arc<Self>, key: Key) -> Result<Bytes, Failure> {
        tokio::time::timeout(ANSWER_WITHIN, self.ask(key))
            .await
            .unwrap_or(Err(Failure::TimedOut))
    }

    async fn ask(&self, key: Key) -> Result<Bytes, Failure> {
        self.credential.tried().await;
        let token = self.credential.token();
        let request = self.http.get(address(&self.api, &path(key)));
        let response = with_our_headers(request, token.as_deref())
            .send()
            .await
            .map_err(|e| failure(&e))?;
        match response.status() {
            StatusCode::OK => read(response).await,
            refused @ (StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::NOT_FOUND
            | StatusCode::TOO_MANY_REQUESTS) => {
                if refused == StatusCode::UNAUTHORIZED && token.is_some() {
                    self.credential.was_refused();
                }
                Err(Failure::Refused(refused))
            }
            _ => Err(Failure::Failed),
        }
    }
}

fn path(key: Key) -> String {
    let repository = format!("/repos/{OWNER}/{REPOSITORY}");
    match key {
        Key::Repository => repository,
        Key::Contributors => format!("{repository}/contributors?per_page=100"),
        Key::Stargazers(Page(page)) => {
            format!("{repository}/stargazers?per_page=100&page={page}")
        }
    }
}
