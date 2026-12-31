//! What a browser may do with an answer: the three headers that say so.
//!
//! The demo sends them from both servers. The homepage server sends them on
//! everything else as well, with a policy of its own.

use axum::http::{HeaderName, HeaderValue, header};
use axum::response::Response;

use crate::served_config::BrowserTelemetry;

/// Built once, at start, and set on each answer.
#[derive(Clone, Debug)]
pub struct Restrictions([(HeaderName, HeaderValue); 3]);

impl Restrictions {
    /// With this `Content-Security-Policy`, and the two headers that keep a
    /// browser from guessing a type or passing a full address on.
    pub fn new(policy: &str) -> Self {
        Self([
            (
                header::CONTENT_SECURITY_POLICY,
                // The policies are ASCII, so this cannot fail. If one ever
                // did, the strictest is the safe answer.
                HeaderValue::from_str(policy)
                    .unwrap_or_else(|_| HeaderValue::from_static("default-src 'self'")),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::REFERRER_POLICY,
                HeaderValue::from_static("strict-origin-when-cross-origin"),
            ),
        ])
    }

    /// The demo's: telemetry's `connect-src` (spec 086,
    /// contracts/served-config-and-csp.md).
    pub fn demo(telemetry: &BrowserTelemetry) -> Self {
        Self::new(&telemetry.connect_src())
    }

    /// Set on an answer, over whatever it says already.
    pub fn on(&self, mut response: Response) -> Response {
        for (name, value) in &self.0 {
            response.headers_mut().insert(name, value.clone());
        }
        response
    }
}
