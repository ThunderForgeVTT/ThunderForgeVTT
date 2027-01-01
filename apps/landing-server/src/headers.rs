//! What every answer has in common, whatever gave it: a file, a refusal or a
//! failure.

use std::sync::Arc;

use axum::body::{Body, HttpBody as _};
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use thunderforge_site::restrictions::Restrictions;
use thunderforge_site::served_config::BrowserTelemetry;

/// The homepage's restrictions and the demo's, built once.
#[derive(Clone)]
pub struct Policies(Arc<[Restrictions; 2]>);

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
        Self(Arc::new([
            Restrictions::new(&homepage),
            Restrictions::demo(telemetry),
        ]))
    }

    fn for_path(&self, path: &str) -> Restrictions {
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
    let restrictions = policies.for_path(request.uri().path());
    let response = match *request.method() {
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
    restrictions.on(response)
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
