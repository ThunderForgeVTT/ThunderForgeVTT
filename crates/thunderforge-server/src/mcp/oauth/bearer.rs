//! The door in front of `/mcp` (spec 107, contracts/mcp.md).
//!
//! TODO(shared): mcp-oauth-authorization-server
//!
//! Two refusals, in this order: the instance has assistants switched off
//! (`403`, FR-030), or the request has no live access token (`401`, with the
//! `WWW-Authenticate` header that tells a client where to find the
//! authorization server). Otherwise the connection's [`McpGrant`] goes on the
//! request for the executor. Both the switch and each token's grant are
//! cached for five seconds (SC-006), so the database is not asked on every
//! call. A grant is forgotten sooner when its connection ends (spec 124 R1):
//! the cache is the process's [`GrantCaches`], which the request that ends a
//! connection and the listener hearing `assistant_connection_ended` empty.

use std::sync::Arc;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::tokens::{grant_for_access_token, hash_secret};
use crate::mcp::grant::{CACHE_FOR, GrantCaches, McpGrant, TtlCache};
use crate::settings::features::{AI_ASSISTANTS, flag_on};
use crate::state::AppState;

pub const SWITCHED_OFF_BODY: &str = r#"{"error":"assistants are switched off on this instance"}"#;

pub struct Bearer {
    state: AppState,
    /// The instance's public origin, for the `WWW-Authenticate` header.
    origin: String,
    switch: TtlCache<(), bool>,
    /// `Some` only in tests: the switch's value, instead of reading it (it
    /// is instance-wide, so a test that turned it on would race the rest).
    switch_override: Option<bool>,
    /// The process's grant cache (spec 124 R1): forgotten when a
    /// connection ends, on any process.
    grants: Arc<GrantCaches>,
}

impl Bearer {
    pub fn new(state: AppState, origin: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            origin: origin.into().trim_end_matches('/').to_owned(),
            grants: state.assistant_grants.clone(),
            switch: TtlCache::new(CACHE_FOR),
            switch_override: None,
            state,
        })
    }

    /// Tests only: the door as if the switch were `on`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_switch(state: AppState, origin: impl Into<String>, on: bool) -> Arc<Self> {
        Arc::new(Self {
            origin: origin.into().trim_end_matches('/').to_owned(),
            grants: state.assistant_grants.clone(),
            switch: TtlCache::new(CACHE_FOR),
            switch_override: Some(on),
            state,
        })
    }

    async fn switched_on(&self) -> bool {
        if let Some(on) = self.switch_override {
            return on;
        }
        let now = Instant::now();
        if let Some(on) = self.switch.get(&(), now) {
            return on;
        }
        // Unreadable settings keep the door shut.
        let on = flag_on(&self.state, AI_ASSISTANTS).await.unwrap_or(false);
        self.switch.put((), on, now);
        on
    }

    async fn grant(&self, secret: &str) -> Option<McpGrant> {
        let key = hash_secret(secret);
        let now = Instant::now();
        if let Some(found) = self.grants.get(&key, now) {
            return found;
        }
        let epoch = self.grants.epoch();
        let mut conn = crate::db::acquire(&self.state.pg).await.ok()?;
        let found = grant_for_access_token(&mut conn, secret, chrono::Utc::now())
            .await
            .ok()?;
        self.grants.put_if_unchanged(epoch, key, found.clone(), now);
        found
    }
}

/// The token in an `Authorization: Bearer <token>` header.
pub fn bearer_token(value: Option<&HeaderValue>) -> Option<&str> {
    let value = value?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

pub fn www_authenticate(origin: &str) -> String {
    format!(r#"Bearer resource_metadata="{origin}/.well-known/oauth-protected-resource""#)
}

pub fn unauthorized(origin: &str) -> Response {
    let mut response = StatusCode::UNAUTHORIZED.into_response();
    if let Ok(value) = HeaderValue::from_str(&www_authenticate(origin)) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

pub fn switched_off() -> Response {
    (
        StatusCode::FORBIDDEN,
        [(header::CONTENT_TYPE, "application/json")],
        Body::from(SWITCHED_OFF_BODY),
    )
        .into_response()
}

/// The middleware: `axum::middleware::from_fn_with_state(bearer, require_grant)`.
pub async fn require_grant(
    State(bearer): State<Arc<Bearer>>,
    mut request: Request,
    next: Next,
) -> Response {
    if !bearer.switched_on().await {
        return switched_off();
    }
    let Some(secret) = bearer_token(request.headers().get(header::AUTHORIZATION)) else {
        return unauthorized(&bearer.origin);
    };
    let Some(grant) = bearer.grant(secret).await else {
        return unauthorized(&bearer.origin);
    };
    request.extensions_mut().insert(grant);
    next.run(request).await
}

#[cfg(test)]
#[path = "bearer_tests.rs"]
mod tests;
