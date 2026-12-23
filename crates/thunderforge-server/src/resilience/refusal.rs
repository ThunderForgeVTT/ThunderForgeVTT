//! Spec 127 (contracts/refusals.md): every budget a request can exceed
//! answers with a clear refusal, never a panic and never internals.
//!
//! [`RefusalReason`] is the fixed list; its string is the only value the
//! `reason` label of `thunderforge.refusals` ever takes. Each surface renders
//! a [`Refusal`] its own way: an HTTP response, a GraphQL error, a WebSocket
//! close, or a feature's existing error (which then calls [`Refusal::count`]).

use std::sync::atomic::{AtomicU64, Ordering};

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Why a request was refused. The fixed list in contracts/refusals.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusalReason {
    BodySize,
    Busy,
    Timeout,
    DbUnavailable,
    LiteralNesting,
    Depth,
    Complexity,
    Aliases,
    Fields,
    Subscriptions,
    WsMessage,
    Nesting,
    ImageLimits,
}

impl RefusalReason {
    pub const ALL: [RefusalReason; 13] = [
        Self::BodySize,
        Self::Busy,
        Self::Timeout,
        Self::DbUnavailable,
        Self::LiteralNesting,
        Self::Depth,
        Self::Complexity,
        Self::Aliases,
        Self::Fields,
        Self::Subscriptions,
        Self::WsMessage,
        Self::Nesting,
        Self::ImageLimits,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BodySize => "body_size",
            Self::Busy => "busy",
            Self::Timeout => "timeout",
            Self::DbUnavailable => "db_unavailable",
            Self::LiteralNesting => "literal_nesting",
            Self::Depth => "depth",
            Self::Complexity => "complexity",
            Self::Aliases => "aliases",
            Self::Fields => "fields",
            Self::Subscriptions => "subscriptions",
            Self::WsMessage => "ws_message",
            Self::Nesting => "nesting",
            Self::ImageLimits => "image_limits",
        }
    }

    /// A GraphQL budget: rendered as a `BUDGET_EXCEEDED` error.
    pub const fn is_graphql(self) -> bool {
        matches!(
            self,
            Self::LiteralNesting
                | Self::Depth
                | Self::Complexity
                | Self::Aliases
                | Self::Fields
                | Self::Subscriptions
        )
    }

    /// The budget's name in a sentence.
    const fn noun(self) -> &'static str {
        match self {
            Self::LiteralNesting => "literal nesting",
            Self::Aliases => "alias",
            Self::Fields => "field",
            Self::Subscriptions => "subscription",
            Self::BodySize => "body size",
            Self::WsMessage => "message size",
            Self::ImageLimits => "image size",
            other => other.as_str(),
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

static COUNTS: [AtomicU64; 13] = [const { AtomicU64::new(0) }; 13];

/// How many refusals of `reason` this process has rendered.
pub fn refusal_count(reason: RefusalReason) -> u64 {
    COUNTS[reason.index()].load(Ordering::Relaxed)
}

/// One refusal: why, and the budget it exceeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub reason: RefusalReason,
    pub limit: u64,
}

impl Refusal {
    pub const fn new(reason: RefusalReason, limit: u64) -> Self {
        Self { reason, limit }
    }

    /// Records it in `thunderforge.refusals{reason}`. Rendering counts, so
    /// call this only where a feature renders its own shape.
    pub fn count(&self) {
        COUNTS[self.reason.index()].fetch_add(1, Ordering::Relaxed);
        if let Some(r) = crate::telemetry::instruments::recorders() {
            r.refusals.add(
                1,
                &[opentelemetry::KeyValue::new("reason", self.reason.as_str())],
            );
        }
    }

    /// The sentence a person (or an assistant) reads.
    pub fn message(&self) -> String {
        format!(
            "The query exceeds the {} budget ({}).",
            self.reason.noun(),
            self.limit
        )
    }

    /// The GraphQL error: `extensions.code = "BUDGET_EXCEEDED"`, with the
    /// budget's name and its limit. Counts the refusal.
    pub fn graphql_error(&self) -> async_graphql::ServerError {
        self.count();
        self.graphql_error_uncounted()
    }

    fn graphql_error_uncounted(&self) -> async_graphql::ServerError {
        let mut ext = async_graphql::ErrorExtensionValues::default();
        ext.set("code", "BUDGET_EXCEEDED");
        ext.set("budget", self.reason.as_str());
        ext.set("limit", self.limit);
        let mut error = async_graphql::ServerError::new(self.message(), None);
        error.extensions = Some(ext);
        error
    }

    /// The HTTP response (contracts/refusals.md). Counts the refusal.
    pub fn into_response(self) -> Response {
        self.count();
        if self.reason.is_graphql() {
            let error = self.graphql_error_uncounted();
            return (
                StatusCode::OK,
                Json(serde_json::json!({ "errors": [error] })),
            )
                .into_response();
        }
        let (status, retry, body) = match self.reason {
            RefusalReason::BodySize => (
                StatusCode::PAYLOAD_TOO_LARGE,
                false,
                serde_json::json!({ "error": "body_size", "limit": self.limit }),
            ),
            RefusalReason::Busy => (
                StatusCode::SERVICE_UNAVAILABLE,
                true,
                serde_json::json!({ "error": "busy" }),
            ),
            RefusalReason::Timeout => (
                StatusCode::SERVICE_UNAVAILABLE,
                false,
                serde_json::json!({ "error": "timeout" }),
            ),
            RefusalReason::DbUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                true,
                serde_json::json!({ "error": "db_unavailable" }),
            ),
            RefusalReason::WsMessage => (
                StatusCode::PAYLOAD_TOO_LARGE,
                false,
                serde_json::json!({ "error": "ws_message", "limit": self.limit }),
            ),
            other => (
                StatusCode::UNPROCESSABLE_ENTITY,
                false,
                serde_json::json!({ "error": other.as_str(), "limit": self.limit }),
            ),
        };
        let mut response = (status, Json(body)).into_response();
        if retry {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        }
        response
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        Refusal::into_response(self)
    }
}
