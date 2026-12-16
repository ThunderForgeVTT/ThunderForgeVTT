//! The authorisation server's state (contracts/oauth.md): clients, consent
//! requests, codes and the token pairs they become.
//!
//! TODO(shared): mcp-oauth-authorization-server. What the shared crate would
//! own is the protocol (redirect rules, PKCE, single-use codes, refresh
//! rotation); what stays here is the storage and the consent decision.
//!
//! Over one connection, so every rule is tested without HTTP. The sqlx side
//! (spec 109) is in `store_pg.rs`; the Diesel originals here stay for the
//! assistants area's callers until they move.

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use uuid::Uuid;

use super::tokens::{hash_secret, new_secret};
use crate::mcp::grant::Perspective;
use crate::mcp::models::{
    AssistantClient, AssistantConnectionWorld, NewAssistantClient, NewAssistantConnection,
};
use crate::mcp::scopes::parse_scopes;
use crate::schema::{
    assistant_auth_codes, assistant_clients, assistant_connection_worlds, assistant_connections,
    assistant_consent_requests,
};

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

/// Registers a public client; returns its `client_id`.
pub fn register(
    conn: &mut PgConnection,
    request: &Registration,
) -> Result<RegisteredClient, String> {
    check_registration(request)?;
    let name = client_name(request.client_name.as_deref());
    let client_id = Uuid::new_v4().to_string();
    insert_client(conn, &client_id, &name, &request.redirect_uris, "dynamic")
        .map_err(|e| e.to_string())?;
    Ok(RegisteredClient {
        client_id,
        client_name: name,
        redirect_uris: request.redirect_uris.clone(),
    })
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

pub fn insert_client(
    conn: &mut PgConnection,
    client_id: &str,
    name: &str,
    redirect_uris: &[String],
    registration: &str,
) -> QueryResult<AssistantClient> {
    diesel::insert_into(assistant_clients::table)
        .values(NewAssistantClient {
            client_id,
            client_name: name,
            redirect_uris: redirect_uris.iter().cloned().map(Some).collect(),
            registration,
        })
        .on_conflict(assistant_clients::client_id)
        .do_update()
        .set((
            assistant_clients::client_name.eq(name),
            assistant_clients::redirect_uris.eq(redirect_uris
                .iter()
                .cloned()
                .map(Some)
                .collect::<Vec<_>>()),
        ))
        .returning(AssistantClient::as_returning())
        .get_result(conn)
}

pub fn find_client(
    conn: &mut PgConnection,
    client_id: &str,
) -> QueryResult<Option<AssistantClient>> {
    assistant_clients::table
        .filter(assistant_clients::client_id.eq(client_id))
        .select(AssistantClient::as_select())
        .first(conn)
        .optional()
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

/// Checks a request against its client and opens a consent request.
pub fn begin(
    conn: &mut PgConnection,
    client: &AssistantClient,
    request: &AuthorizeRequest,
    resource: &str,
    now: DateTime<Utc>,
) -> Result<Uuid, AuthorizeError> {
    let CheckedAuthorize {
        redirect_uri,
        challenge,
        scopes,
    } = check_authorize(client, request, resource)?;
    diesel::insert_into(assistant_consent_requests::table)
        .values((
            assistant_consent_requests::client_id.eq(client.id),
            assistant_consent_requests::redirect_uri.eq(&redirect_uri),
            assistant_consent_requests::state.eq(&request.state),
            assistant_consent_requests::code_challenge.eq(challenge),
            assistant_consent_requests::requested_scopes
                .eq(scopes.into_iter().map(Some).collect::<Vec<_>>()),
            assistant_consent_requests::expires_at.eq(now + CONSENT_LIFETIME),
        ))
        .returning(assistant_consent_requests::id)
        .get_result(conn)
        .map_err(|e| AuthorizeError::Page(e.to_string()))
}

/// A consent request still waiting for its person.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = assistant_consent_requests)]
#[diesel(check_for_backend(diesel::pg::Pg))]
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

/// An undecided, unexpired request, which `user_id` may answer: the first
/// person to open it claims it.
pub fn open_request(
    conn: &mut PgConnection,
    id: Uuid,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> QueryResult<Option<ConsentRequest>> {
    let Some(request) = assistant_consent_requests::table
        .find(id)
        .select(ConsentRequest::as_select())
        .first(conn)
        .optional()?
    else {
        return Ok(None);
    };
    if request.decided_at.is_some() || request.expires_at <= now {
        return Ok(None);
    }
    match request.user_id {
        Some(owner) if owner != user_id => Ok(None),
        Some(_) => Ok(Some(request)),
        None => {
            diesel::update(assistant_consent_requests::table.find(id))
                .filter(assistant_consent_requests::user_id.is_null())
                .set(assistant_consent_requests::user_id.eq(user_id))
                .execute(conn)?;
            Ok(Some(ConsentRequest {
                user_id: Some(user_id),
                ..request
            }))
        }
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

/// Approves `request`: makes the connection and its worlds, and a code. The
/// URL to send the person to. `scopes` are what the person kept of those
/// asked for; the caller checks they are a subset.
pub fn approve(
    conn: &mut PgConnection,
    request: &ConsentRequest,
    user_id: Uuid,
    worlds: &[ApprovedWorld],
    scopes: &[String],
    now: DateTime<Utc>,
) -> QueryResult<String> {
    conn.transaction(|conn| {
        let client: AssistantClient = assistant_clients::table
            .find(request.client_id)
            .select(AssistantClient::as_select())
            .first(conn)?;
        let connection_id: Uuid = diesel::insert_into(assistant_connections::table)
            .values(NewAssistantConnection {
                user_id,
                client_id: client.id,
                client_name: &client.client_name,
                scopes: scopes.iter().cloned().map(Some).collect(),
                created_by: user_id,
                updated_by: user_id,
            })
            .returning(assistant_connections::id)
            .get_result(conn)?;
        for world in worlds {
            diesel::insert_into(assistant_connection_worlds::table)
                .values(AssistantConnectionWorld {
                    connection_id,
                    world_id: world.world_id,
                    perspective: world.perspective.as_str().to_owned(),
                    actor_id: match world.perspective {
                        Perspective::GameMaster => None,
                        Perspective::Character => world.actor_id,
                    },
                })
                .execute(conn)?;
        }
        let code = new_secret();
        diesel::insert_into(assistant_auth_codes::table)
            .values((
                assistant_auth_codes::code_hash.eq(hash_secret(&code)),
                assistant_auth_codes::connection_id.eq(connection_id),
                assistant_auth_codes::consent_request_id.eq(request.id),
                assistant_auth_codes::expires_at.eq(now + CODE_LIFETIME),
            ))
            .execute(conn)?;
        decide(conn, request.id, "granted", now)?;
        Ok(redirect_with(
            &request.redirect_uri,
            &[("code", &code)],
            request.state.as_deref(),
        ))
    })
}

/// Declines `request`; the URL to send the person back to.
pub fn decline(
    conn: &mut PgConnection,
    request: &ConsentRequest,
    now: DateTime<Utc>,
) -> QueryResult<String> {
    decide(conn, request.id, "declined", now)?;
    Ok(redirect_with(
        &request.redirect_uri,
        &[("error", "access_denied")],
        request.state.as_deref(),
    ))
}

fn decide(
    conn: &mut PgConnection,
    id: Uuid,
    outcome: &str,
    now: DateTime<Utc>,
) -> QueryResult<usize> {
    diesel::update(assistant_consent_requests::table.find(id))
        .set((
            assistant_consent_requests::decided_at.eq(now),
            assistant_consent_requests::outcome.eq(outcome),
        ))
        .execute(conn)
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

/// Ends a connection, saying why.
pub fn revoke_connection(
    conn: &mut PgConnection,
    connection_id: Uuid,
    reason: &str,
    now: DateTime<Utc>,
) -> QueryResult<usize> {
    diesel::update(assistant_connections::table.find(connection_id))
        .filter(assistant_connections::revoked_at.is_null())
        .set((
            assistant_connections::revoked_at.eq(now),
            assistant_connections::revoked_reason.eq(reason),
        ))
        .execute(conn)
}

pub use super::store_pg::{
    approve_pg, begin_pg, decline_pg, exchange_code, find_client_pg, insert_client_pg,
    open_request_pg, refresh, register_pg, revoke, revoke_connection_pg,
};

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
