//! What every answer has in common, whatever gave it: a file, a refusal or a
//! failure.

use std::sync::Arc;

use axum::body::{Body, HttpBody as _};
use axum::extract::{Request, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use thunderforge_site::served_config::BrowserTelemetry;

/// The two `Content-Security-Policy` values, built once.
#[derive(Clone)]
pub struct Policies(Arc<[HeaderValue; 2]>);

impl Policies {
    pub fn new(telemetry: &BrowserTelemetry) -> Self {
        let origin = telemetry
            .outside_origin()
            .map(|origin| format!(" {origin}"))
            .unwrap_or_default();
        let homepage = format!(
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
             style-src 'self' 'unsafe-inline'; \
             img-src 'self' data: https://avatars.githubusercontent.com; \
             font-src 'self'; connect-src 'self'{origin}; frame-ancestors 'none'; \
             base-uri 'self'; form-action 'none'"
        );
        // An origin is ASCII, so neither value can fail. If one ever did, the
        // strictest policy is the safe answer.
        let value = |policy: &str| {
            HeaderValue::from_str(policy)
                .unwrap_or_else(|_| HeaderValue::from_static("default-src 'self'"))
        };
        Self(Arc::new([
            value(&homepage),
            value(&telemetry.connect_src()),
        ]))
    }

    fn for_path(&self, path: &str) -> HeaderValue {
        let demo = path == "/demo" || path.starts_with("/demo/");
        self.0[usize::from(demo)].clone()
    }
}

/// GET and HEAD only, and the security headers on whatever comes back.
///
/// HEAD is answered as GET with the body dropped, so its headers are GET's:
/// the compression layer would otherwise see an empty body and leave
/// `Content-Encoding` out.
pub async fn every_answer(
    State(policies): State<Policies>,
    mut request: Request,
    next: Next,
) -> Response {
    let policy = policies.for_path(request.uri().path());
    let mut response = match *request.method() {
        Method::GET => next.run(request).await,
        Method::HEAD => {
            *request.method_mut() = Method::GET;
            without_body(next.run(request).await)
        }
        _ => (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "GET, HEAD")],
        )
            .into_response(),
    };
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, policy),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ),
    ] as [(HeaderName, HeaderValue); 3]
    {
        response.headers_mut().insert(name, value);
    }
    response
}

fn without_body(mut response: Response) -> Response {
    if let Some(length) = response.body().size_hint().exact() {
        response
            .headers_mut()
            .entry(header::CONTENT_LENGTH)
            .or_insert(length.into());
    }
    *response.body_mut() = Body::empty();
    response
}
