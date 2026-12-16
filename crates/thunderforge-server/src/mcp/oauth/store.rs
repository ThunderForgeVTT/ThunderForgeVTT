//! The authorisation server's state (contracts/oauth.md): clients, consent
//! requests, codes and the token pairs they become.
//!
//! TODO(shared): mcp-oauth-authorization-server. What the shared crate would
//! own is the protocol (redirect rules, PKCE, single-use codes, refresh
//! rotation); what stays here is the storage and the consent decision.
//!
//! Over one connection, so every rule is tested without HTTP. The writes
//! (spec 109) are in `store_pg.rs`; the rules they share are here.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::mcp::grant::Perspective;
use crate::mcp::models::AssistantClient;
use crate::mcp::scopes::parse_scopes;

/// How long a person has to answer a consent request.
pub const CONSENT_LIFETIME: chrono::Duration = chrono::Duration::minutes(10);
/// How long a code waits for its exchange.
pub const CODE_LIFETIME: chrono::Duration = chrono::Duration::seconds(60);

/// Why a redirect URI is refused, or `Ok`.
///
/// `https`; `http` only to loopback; or a private-use scheme, which has a
/// dot in it (RFC 8252 §7.1). Never a wildcard, never a fragment.
pub fn check_redirect(uri: &str) -> Result<(), String> {
    if uri.contains('*') {
        return Err("a redirect URI may not hold a wildcard".to_owned());
    }
    let url = url::Url::parse(uri).map_err(|_| format!("`{uri}` is not a URL"))?;
    if url.fragment().is_some() {
        return Err("a redirect URI may not hold a fragment".to_owned());
    }
    match url.scheme() {
        "https" => Ok(()),
        "http" => match url.host_str() {
            Some("localhost" | "127.0.0.1" | "[::1]") => Ok(()),
            _ => Err("`http` redirects are only for loopback".to_owned()),
        },
        scheme if scheme.contains('.') => Ok(()),
        scheme => Err(format!(
            "`{scheme}:` is not a redirect this server sends to"
        )),
    }
}

/// Whether a requested redirect URI is one the client registered.
///
/// Exact, except that an `http` loopback redirect matches whatever port it
/// asks for (RFC 8252 §7.3): a native client listens on a port it picks at
/// run time, so it registers `http://localhost/callback` and returns to
/// `http://localhost:52578/callback`. Scheme, host, path and query must still
/// match.
pub fn redirect_matches(registered: &str, requested: &str) -> bool {
    if registered == requested {
        return true;
    }
    let (Ok(reg), Ok(req)) = (url::Url::parse(registered), url::Url::parse(requested)) else {
        return false;
    };
    let loopback = |u: &url::Url| {
        u.scheme() == "http" && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    };
    loopback(&reg)
        && loopback(&req)
        && reg.host_str() == req.host_str()
        && reg.path() == req.path()
        && reg.query() == req.query()
        && req.fragment().is_none()
}

/// A registration request (RFC 7591), as far as it is read.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct Registration {
    pub client_name: Option<String>,
    #[serde(default)]
    pub redirect_uris: Vec<String>,
    pub token_endpoint_auth_method: Option<String>,
    #[serde(default)]
    pub grant_types: Vec<String>,
    #[serde(default)]
    pub response_types: Vec<String>,
}

/// Why a registration request is refused, or `Ok`: public clients only,
/// with redirects this server sends to, asking only for what is offered.
pub(super) fn check_registration(request: &Registration) -> Result<(), String> {
    let method = request
        .token_endpoint_auth_method
        .as_deref()
        .unwrap_or("none");
    if method != "none" {
        return Err(
            "only public clients register here: token_endpoint_auth_method must be `none`"
                .to_owned(),
        );
    }
    if request.redirect_uris.is_empty() {
        return Err("at least one redirect URI".to_owned());
    }
    for uri in &request.redirect_uris {
        check_redirect(uri)?;
    }
    for grant in &request.grant_types {
        if grant != "authorization_code" && grant != "refresh_token" {
            return Err(format!("grant type `{grant}` is not offered"));
        }
    }
    for response in &request.response_types {
        if response != "code" {
            return Err(format!("response type `{response}` is not offered"));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RegisteredClient {
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
}

/// A client's name as it names itself, trimmed to what the column holds.
pub fn client_name(name: Option<&str>) -> String {
    let name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Unnamed assistant");
    name.chars().take(100).collect()
}

/// What `/oauth/authorize` was asked.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct AuthorizeRequest {
    pub response_type: Option<String>,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub state: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub scope: Option<String>,
    pub resource: Option<String>,
}

/// Why an authorisation is refused. Before the redirect is trusted the
/// person sees the reason; after, the client is told on its redirect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizeError {
    Page(String),
    Redirect {
        redirect_uri: String,
        state: Option<String>,
        error: &'static str,
        description: String,
    },
}

/// What an authorisation request asks for, once it has passed every check:
/// the redirect, the PKCE challenge and the scopes.
pub(super) struct CheckedAuthorize {
    pub(super) redirect_uri: String,
    pub(super) challenge: String,
    pub(super) scopes: Vec<String>,
}

/// Checks a request against its client, or says why it is refused.
pub(super) fn check_authorize(
    client: &AssistantClient,
    request: &AuthorizeRequest,
    resource: &str,
) -> Result<CheckedAuthorize, AuthorizeError> {
    let Some(redirect_uri) = request.redirect_uri.clone() else {
        return Err(AuthorizeError::Page(
            "the request names no redirect URI".to_owned(),
        ));
    };
    if !client
        .redirect_uris
        .iter()
        .flatten()
        .any(|u| redirect_matches(u, &redirect_uri))
    {
        return Err(AuthorizeError::Page(
            "the redirect URI is not one this client registered".to_owned(),
        ));
    }
    let refuse = |error: &'static str, description: &str| AuthorizeError::Redirect {
        redirect_uri: redirect_uri.clone(),
        state: request.state.clone(),
        error,
        description: description.to_owned(),
    };
    if request.response_type.as_deref() != Some("code") {
        return Err(refuse(
            "unsupported_response_type",
            "only `code` is offered",
        ));
    }
    if request.code_challenge_method.as_deref() != Some("S256") {
        return Err(refuse("invalid_request", "PKCE with S256 is required"));
    }
    let Some(challenge) = request.code_challenge.clone().filter(|c| c.len() >= 43) else {
        return Err(refuse("invalid_request", "a code_challenge is required"));
    };
    if request.resource.as_deref() != Some(resource) {
        return Err(refuse(
            "invalid_target",
            "the resource must be this server's /mcp",
        ));
    }
    let scopes = parse_scopes(request.scope.as_deref().unwrap_or("world:read"))
        .map_err(|e| refuse("invalid_scope", &e))?;
    Ok(CheckedAuthorize {
        redirect_uri,
        challenge,
        scopes: scopes.into_iter().collect(),
    })
}

/// A consent request still waiting for its person.
#[derive(Debug, Clone)]
pub struct ConsentRequest {
    pub id: Uuid,
    pub client_id: Uuid,
    pub redirect_uri: String,
    pub state: Option<String>,
    pub code_challenge: String,
    pub requested_scopes: Vec<Option<String>>,
    pub user_id: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
    pub outcome: Option<String>,
    pub expires_at: DateTime<Utc>,
}

impl ConsentRequest {
    pub fn scopes(&self) -> Vec<String> {
        self.requested_scopes.iter().flatten().cloned().collect()
    }
}

/// One world the person approved, already checked by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovedWorld {
    pub world_id: Uuid,
    pub perspective: Perspective,
    pub actor_id: Option<Uuid>,
}

pub(super) fn redirect_with(uri: &str, pairs: &[(&str, &str)], state: Option<&str>) -> String {
    let mut url = url::Url::parse(uri).expect("checked when registered");
    {
        let mut query = url.query_pairs_mut();
        for (key, value) in pairs {
            query.append_pair(key, value);
        }
        if let Some(state) = state {
            query.append_pair("state", state);
        }
    }
    url.to_string()
}

/// What the token endpoint answers on success.
#[derive(Debug, Clone, serde::Serialize)]
pub struct TokenPair {
    pub access_token: String,
    pub token_type: &'static str,
    pub expires_in: i64,
    pub refresh_token: String,
    pub scope: String,
}

/// Why the token endpoint refuses (RFC 6749 §5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenError {
    pub error: &'static str,
    pub description: String,
}

pub(super) fn invalid_grant(description: &str) -> TokenError {
    TokenError {
        error: "invalid_grant",
        description: description.to_owned(),
    }
}

pub use super::store_pg::{
    approve_pg, begin_pg, decline_pg, exchange_code, find_client_pg, insert_client_pg,
    open_request_pg, refresh, register_pg, revoke, revoke_connection_pg,
};

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
