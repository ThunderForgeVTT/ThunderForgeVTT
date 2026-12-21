//! The authorisation server's endpoints (contracts/oauth.md).
//!
//! TODO(shared): mcp-oauth-authorization-server.
//!
//! Every endpoint answers `403` while the operator's switch is off, and is
//! rate limited per address as sign-in is. The consent itself is a web page
//! (`/connect/assistant`), which decides through GraphQL.

use std::sync::Arc;

use axum::extract::{Form, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use super::client_metadata;
use super::store::{self, AuthorizeError, AuthorizeRequest, Registration, TokenError};
use super::tokens::hash_secret;
use crate::mcp::access::{Refusal, may_connect_given};
use crate::mcp::mount::{PATH, protected_resource_metadata};
use crate::mcp::scopes::SCOPES;
use crate::state::AppState;

/// Where the person consents.
pub const CONSENT_PAGE: &str = "/connect/assistant";

#[derive(Clone)]
pub struct OAuth {
    pub state: AppState,
    /// The instance's public origin, without a trailing slash.
    pub origin: String,
    /// The operator's switch as given rather than read (tests), or `None`.
    pub switch: Option<bool>,
    pub http: reqwest::Client,
}

impl OAuth {
    pub fn new(state: AppState, origin: &str) -> Self {
        OAuth {
            state,
            origin: origin.trim_end_matches('/').to_owned(),
            switch: None,
            http: client_metadata::http_client(),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_switch(mut self, on: bool) -> Self {
        self.switch = Some(on);
        self
    }

    fn resource(&self) -> String {
        format!("{}{PATH}", self.origin)
    }

    async fn switched_on(&self) -> bool {
        match self.switch {
            Some(on) => on,
            None => crate::settings::features::flag_on(
                &self.state,
                crate::settings::features::AI_ASSISTANTS,
            )
            .await
            .unwrap_or(false),
        }
    }
}

/// The routes, to merge at the root of the app.
pub fn router(oauth: OAuth) -> Router {
    Router::new()
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource",
            get(resource_metadata),
        )
        .route("/oauth/register", post(register))
        .route("/oauth/authorize", get(authorize))
        .route("/oauth/token", post(token))
        .route("/oauth/revoke", post(revoke))
        .route_layer(axum::middleware::from_fn_with_state(
            Arc::new(oauth.clone()),
            switched_off,
        ))
        .layer(axum::middleware::from_fn(
            crate::auth_middleware::rate_limit_auth_requests,
        ))
        .layer(axum::middleware::from_fn(count))
        .with_state(Arc::new(oauth))
}

/// Spec 107 (R13): counts each request by endpoint and outcome. The
/// endpoint is one of a fixed set, never the path as sent.
async fn count(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let endpoint = endpoint_of(request.uri().path());
    let response = next.run(request).await;
    if let Some(r) = crate::telemetry::instruments::recorders() {
        let status = response.status();
        let outcome = if status.is_server_error() {
            "error"
        } else if status.is_client_error() {
            "refused"
        } else {
            "ok"
        };
        r.mcp_oauth.add(
            1,
            &[
                opentelemetry::KeyValue::new("endpoint", endpoint),
                opentelemetry::KeyValue::new("outcome", outcome),
            ],
        );
    }
    response
}

pub(crate) fn endpoint_of(path: &str) -> &'static str {
    match path {
        "/oauth/register" => "register",
        "/oauth/authorize" => "authorize",
        "/oauth/token" => "token",
        "/oauth/revoke" => "revoke",
        _ => "metadata",
    }
}

async fn switched_off(
    State(oauth): State<Arc<OAuth>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if oauth.switched_on().await {
        next.run(request).await
    } else {
        (StatusCode::FORBIDDEN, Json(json!({ "error": "access_denied", "error_description": Refusal::SwitchedOff.message() })))
            .into_response()
    }
}

pub fn authorization_server_metadata_for(origin: &str) -> serde_json::Value {
    json!({
        "issuer": origin,
        "authorization_endpoint": format!("{origin}/oauth/authorize"),
        "token_endpoint": format!("{origin}/oauth/token"),
        "registration_endpoint": format!("{origin}/oauth/register"),
        "revocation_endpoint": format!("{origin}/oauth/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "client_id_metadata_document_supported": true,
        "scopes_supported": SCOPES.iter().map(|(scope, _)| *scope).collect::<Vec<_>>(),
    })
}

async fn authorization_server_metadata(State(oauth): State<Arc<OAuth>>) -> Json<serde_json::Value> {
    Json(authorization_server_metadata_for(&oauth.origin))
}

async fn resource_metadata(State(oauth): State<Arc<OAuth>>) -> Json<serde_json::Value> {
    Json(protected_resource_metadata(&oauth.origin))
}

/// `302 Found`, as OAuth's redirects are.
fn found(location: &str) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, location.to_owned())]).into_response()
}

fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    (
        status,
        Json(json!({ "error": error, "error_description": description })),
    )
        .into_response()
}

// The error is the response the handler answers with, at once and never
// carried further, so boxing it would only add a step.
#[allow(clippy::result_large_err)]
async fn connection(oauth: &OAuth) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, Response> {
    crate::db::acquire(&oauth.state.pg).await.map_err(|_| {
        oauth_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "temporarily_unavailable",
            "no database connection",
        )
    })
}

async fn register(State(oauth): State<Arc<OAuth>>, Json(request): Json<Registration>) -> Response {
    let mut conn = match connection(&oauth).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    match store::register_pg(&mut conn, &request).await {
        Err(why) => {
            let error = if why.contains("redirect") {
                "invalid_redirect_uri"
            } else {
                "invalid_client_metadata"
            };
            oauth_error(StatusCode::BAD_REQUEST, error, &why)
        }
        Ok(client) => (
            StatusCode::CREATED,
            Json(json!({
                "client_id": client.client_id,
                "client_name": client.client_name,
                "redirect_uris": client.redirect_uris,
                "token_endpoint_auth_method": "none",
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
            })),
        )
            .into_response(),
    }
}

fn plain_page(status: StatusCode, why: &str) -> Response {
    let escaped = why
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    (
        status,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        format!(
            "<!doctype html><title>Assistant connection refused</title>\
             <h1>This assistant cannot connect</h1><p>{escaped}</p>"
        ),
    )
        .into_response()
}

async fn authorize(
    State(oauth): State<Arc<OAuth>>,
    Query(request): Query<AuthorizeRequest>,
) -> Response {
    let now = Utc::now();
    let Some(client_id) = request.client_id.clone() else {
        return plain_page(StatusCode::BAD_REQUEST, "The request names no client.");
    };
    let client = if client_metadata::is_document_url(&client_id) {
        match client_metadata::resolve(&oauth.state, &oauth.http, &client_id, now).await {
            Ok(client) => Some(client),
            Err(why) => return plain_page(StatusCode::BAD_REQUEST, &why),
        }
    } else {
        match connection(&oauth).await {
            Err(response) => return response,
            Ok(mut conn) => store::find_client_pg(&mut conn, &client_id)
                .await
                .ok()
                .flatten(),
        }
    };
    let Some(client) = client else {
        return plain_page(
            StatusCode::BAD_REQUEST,
            "This client is not registered here.",
        );
    };
    let resource = oauth.resource();
    let mut conn = match connection(&oauth).await {
        Ok(conn) => conn,
        Err(response) => return response,
    };
    match store::begin_pg(&mut conn, &client, &request, &resource, now).await {
        Ok(id) => found(&format!("{CONSENT_PAGE}?request={id}")),
        Err(AuthorizeError::Page(why)) => plain_page(StatusCode::BAD_REQUEST, &why),
        Err(AuthorizeError::Redirect {
            redirect_uri,
            state,
            error,
            description,
        }) => {
            let mut url = match url::Url::parse(&redirect_uri) {
                Ok(url) => url,
                Err(_) => return plain_page(StatusCode::BAD_REQUEST, &description),
            };
            {
                let mut query = url.query_pairs_mut();
                query
                    .append_pair("error", error)
                    .append_pair("error_description", &description);
                if let Some(state) = &state {
                    query.append_pair("state", state);
                }
            }
            found(url.as_str())
        }
    }
}

#[derive(Debug, Default, serde::Deserialize)]
pub struct TokenRequest {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    client_id: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    scope: Option<String>,
}

fn token_error(e: TokenError) -> Response {
    let status = if e.error == "server_error" {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::BAD_REQUEST
    };
    oauth_error(status, e.error, &e.description)
}

/// The person behind a code or refresh token, for the access gate.
async fn person_of(
    conn: &mut sqlx::PgConnection,
    request: &TokenRequest,
) -> Result<Option<Uuid>, sqlx::Error> {
    let connection: Option<Uuid> = if let Some(code) = &request.code {
        sqlx::query_scalar!(
            "SELECT connection_id FROM assistant_auth_codes WHERE code_hash = $1 LIMIT 1",
            hash_secret(code),
        )
        .fetch_optional(&mut *conn)
        .await?
    } else if let Some(token) = &request.refresh_token {
        sqlx::query_scalar!(
            "SELECT connection_id FROM assistant_tokens WHERE token_hash = $1 LIMIT 1",
            hash_secret(token),
        )
        .fetch_optional(&mut *conn)
        .await?
    } else {
        None
    };
    match connection {
        Some(id) => {
            sqlx::query_scalar!(
                "SELECT user_id FROM assistant_connections WHERE id = $1",
                id,
            )
            .fetch_optional(conn)
            .await
        }
        None => Ok(None),
    }
}

async fn token(State(oauth): State<Arc<OAuth>>, Form(request): Form<TokenRequest>) -> Response {
    let now = Utc::now();
    let Some(client_id) = request.client_id.clone() else {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client",
            "client_id is required",
        );
    };
    // The access gate first: a suspended account gets no new tokens.
    let person = match connection(&oauth).await {
        Ok(mut conn) => person_of(&mut conn, &request).await,
        Err(response) => return response,
    };
    if let Ok(Some(user)) = person {
        match may_connect_given(&oauth.state, user, oauth.switch).await {
            Ok(Ok(())) => {}
            Ok(Err(refusal)) => {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", refusal.message());
            }
            Err(e) => {
                return oauth_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "temporarily_unavailable",
                    &e,
                );
            }
        }
    }
    let answer = match request.grant_type.as_deref() {
        Some("authorization_code") => {
            let (Some(code), Some(redirect_uri), Some(verifier)) = (
                request.code.clone(),
                request.redirect_uri.clone(),
                request.code_verifier.clone(),
            ) else {
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "code, redirect_uri and code_verifier are required",
                );
            };
            let mut conn = match connection(&oauth).await {
                Ok(conn) => conn,
                Err(response) => return response,
            };
            store::exchange_code(&mut conn, &code, &redirect_uri, &client_id, &verifier, now).await
        }
        Some("refresh_token") => {
            let Some(token) = request.refresh_token.clone() else {
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    "refresh_token is required",
                );
            };
            let scope = request.scope.clone();
            let mut conn = match connection(&oauth).await {
                Ok(conn) => conn,
                Err(response) => return response,
            };
            store::refresh(&mut conn, &token, &client_id, scope.as_deref(), now).await
        }
        _ => {
            return oauth_error(
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                "authorization_code or refresh_token",
            );
        }
    };
    match answer {
        Err(e) => token_error(e),
        Ok((_, pair)) => {
            let mut response = Json(pair).into_response();
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response
        }
    }
}

#[derive(Debug, Default, serde::Deserialize)]
pub struct RevokeRequest {
    token: Option<String>,
    client_id: Option<String>,
}

async fn revoke(State(oauth): State<Arc<OAuth>>, Form(request): Form<RevokeRequest>) -> Response {
    if let (Some(token), Some(client_id)) = (request.token, request.client_id)
        && let Ok(mut conn) = connection(&oauth).await
    {
        if let Ok(Some(connection_id)) =
            store::revoke(&mut conn, &token, &client_id, Utc::now()).await
        {
            // Spec 124 (R1): at once here; other processes hear it.
            oauth
                .state
                .assistant_grants
                .forget_connection(connection_id);
        }
    }
    StatusCode::OK.into_response()
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
