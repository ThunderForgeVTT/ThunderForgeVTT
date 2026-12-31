//! The served browser config and the demo's `connect-src`
//! (contracts/served-config-and-csp.md). Both are pure, so a table tests them.
//! The shapes are in `specs/086-full-telemetry/contracts/`.

use axum::Router;
use axum::http::header;
use axum::response::IntoResponse as _;
use axum::routing::get;
use serde_json::{Value, json};
use thunderforge_telemetry_policy::{PROJECT_TELEMETRY_ENDPOINT, Tier};

use crate::restrictions::Restrictions;

/// What browsers are told. Read from the environment by
/// [`crate::browser_telemetry::read`].
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTelemetry {
    pub enabled: bool,
    pub endpoint: String,
    pub sample_rate: f64,
    pub environment: String,
    pub tier: Tier,
    /// The game server's instance. The homepage has none, and says nothing.
    pub instance_id: Option<String>,
}

impl BrowserTelemetry {
    /// Off, as every test stack runs.
    pub fn off() -> Self {
        Self {
            enabled: false,
            endpoint: PROJECT_TELEMETRY_ENDPOINT.to_string(),
            sample_rate: 1.0,
            environment: "self-hosted".to_string(),
            tier: Tier::Anonymous,
            instance_id: None,
        }
    }

    fn clamped_rate(&self) -> f64 {
        if self.sample_rate.is_finite() {
            self.sample_rate.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// The body of `/telemetry.json`. Off is exactly `{"enabled":false}`.
    pub fn served_json(&self) -> Value {
        if !self.enabled {
            return json!({ "enabled": false });
        }
        let mut served = json!({
            "enabled": true,
            "endpoint": self.endpoint,
            "sampleRate": self.clamped_rate(),
            "environment": self.environment,
            "tier": self.tier.as_str(),
        });
        if let Some(id) = &self.instance_id {
            served["instanceId"] = json!(id);
        }
        served
    }

    /// Where browsers send, as a policy names it: nothing when telemetry is
    /// off or browsers cannot send to the endpoint.
    pub fn outside_origin(&self) -> Option<String> {
        self.enabled.then(|| origin_of(&self.endpoint)).flatten()
    }

    /// The `Content-Security-Policy` value for the demo.
    pub fn connect_src(&self) -> String {
        match self.outside_origin() {
            Some(origin) => format!("connect-src 'self' data: blob: {origin}"),
            None => "connect-src 'self' data: blob:".to_string(),
        }
    }
}

/// `/telemetry.json` and `/demo/telemetry.json`: `200`, JSON, never cached.
/// The body is built once, at start (ADR-114), and chosen per request: while
/// `is_open` says no, it is off, so the browser's next page loads no telemetry
/// code. The game server passes its admin switch (spec 115, ADR-124); a server
/// without one passes `|| true`. The demo's copy carries the demo's
/// [`Restrictions`], as every address under `/demo` does.
pub fn router<S>(
    telemetry: &BrowserTelemetry,
    is_open: impl Fn() -> bool + Clone + Send + Sync + 'static,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let on = telemetry.served_json().to_string();
    let off = json!({ "enabled": false }).to_string();
    let serve = move || {
        let body = if is_open() { on.clone() } else { off.clone() };
        async move {
            (
                [
                    (header::CONTENT_TYPE, "application/json"),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                body,
            )
                .into_response()
        }
    };
    let restrictions = Restrictions::demo(telemetry);
    let serve_demo = {
        let serve = serve.clone();
        move || {
            let answer = serve();
            async move { restrictions.on(answer.await) }
        }
    };
    Router::new()
        .route("/telemetry.json", get(serve))
        .route("/demo/telemetry.json", get(serve_demo))
}

/// `scheme://authority` of an http(s) URL, or nothing.
pub(crate) fn origin_of(endpoint: &str) -> Option<String> {
    let url = url::Url::parse(endpoint.trim()).ok()?;
    if url.scheme() != "https" && url.scheme() != "http" {
        return None;
    }
    let origin = url.origin().ascii_serialization();
    (origin != "null").then_some(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(endpoint: &str, tier: Tier) -> BrowserTelemetry {
        BrowserTelemetry {
            enabled: true,
            endpoint: endpoint.to_string(),
            sample_rate: 1.0,
            environment: "self-hosted".to_string(),
            tier,
            instance_id: Some("4f6c1c2e-8a53-4d8e-9a3b-0e2b9e7c6d11".to_string()),
        }
    }

    #[test]
    fn off_has_no_other_keys() {
        let mut b = on("https://otel.example.org", Tier::Operator);
        b.enabled = false;
        assert_eq!(b.served_json().to_string(), r#"{"enabled":false}"#);
        assert_eq!(
            BrowserTelemetry::off().served_json().to_string(),
            r#"{"enabled":false}"#
        );
    }

    #[test]
    fn on_carries_every_field() {
        let b = on(PROJECT_TELEMETRY_ENDPOINT, Tier::Anonymous);
        assert_eq!(
            b.served_json(),
            json!({
                "enabled": true,
                "endpoint": "https://telemetry.thunderforge.dev",
                "sampleRate": 1.0,
                "environment": "self-hosted",
                "tier": "anonymous",
                "instanceId": "4f6c1c2e-8a53-4d8e-9a3b-0e2b9e7c6d11",
            })
        );
        let op = on("https://otel.example.org", Tier::Operator);
        assert_eq!(op.served_json()["tier"], "operator");
    }

    #[test]
    fn a_server_without_an_instance_leaves_the_id_out() {
        let mut b = on(PROJECT_TELEMETRY_ENDPOINT, Tier::Anonymous);
        b.instance_id = None;
        assert_eq!(
            b.served_json(),
            json!({
                "enabled": true,
                "endpoint": "https://telemetry.thunderforge.dev",
                "sampleRate": 1.0,
                "environment": "self-hosted",
                "tier": "anonymous",
            })
        );
    }

    /// The switch is asked on every request, not once at start.
    #[tokio::test]
    async fn a_closed_switch_serves_off() {
        use axum::body::{Body, to_bytes};
        use axum::http::Request;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use tower::ServiceExt as _;

        let open = Arc::new(AtomicBool::new(true));
        let asked = open.clone();
        let config = on(PROJECT_TELEMETRY_ENDPOINT, Tier::Anonymous);
        let app: Router = router(&config, move || asked.load(Ordering::Relaxed));
        for (switch, body) in [
            (true, config.served_json().to_string()),
            (false, r#"{"enabled":false}"#.to_string()),
        ] {
            open.store(switch, Ordering::Relaxed);
            for path in ["/telemetry.json", "/demo/telemetry.json"] {
                let request = Request::get(path).body(Body::empty()).unwrap();
                let response = app.clone().oneshot(request).await.unwrap();
                assert_eq!(response.headers()["cache-control"], "no-store", "{path}");
                let served = to_bytes(response.into_body(), usize::MAX).await.unwrap();
                assert_eq!(served, body.as_bytes(), "{path} {switch}");
            }
        }
    }

    #[test]
    fn the_sample_rate_is_clamped() {
        for (given, served) in [(7.0, 1.0), (-1.0, 0.0), (0.25, 0.25), (f64::NAN, 1.0)] {
            let mut b = on(PROJECT_TELEMETRY_ENDPOINT, Tier::Anonymous);
            b.sample_rate = given;
            assert_eq!(b.served_json()["sampleRate"], served, "{given}");
        }
    }

    #[test]
    fn connect_src_has_the_contracts_three_rows() {
        assert_eq!(
            on(PROJECT_TELEMETRY_ENDPOINT, Tier::Anonymous).connect_src(),
            "connect-src 'self' data: blob: https://telemetry.thunderforge.dev"
        );
        assert_eq!(
            on("https://otel.example.org/otlp", Tier::Operator).connect_src(),
            "connect-src 'self' data: blob: https://otel.example.org"
        );
        assert_eq!(
            BrowserTelemetry::off().connect_src(),
            "connect-src 'self' data: blob:"
        );
    }

    #[test]
    fn an_endpoint_that_is_not_a_url_adds_no_origin() {
        assert_eq!(
            on("not a url", Tier::Anonymous).connect_src(),
            "connect-src 'self' data: blob:"
        );
        assert_eq!(
            on(
                "http://otel-collector.monitoring.svc.cluster.local:4318",
                Tier::Operator
            )
            .connect_src(),
            "connect-src 'self' data: blob: http://otel-collector.monitoring.svc.cluster.local:4318"
        );
    }
}
