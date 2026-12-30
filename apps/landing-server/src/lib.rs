//! `thunderforge-landing-server`: thunderforge.dev on our own server
//! (spec 130, ADR-130).
//!
//! It serves the homepage, the browser demo, the served telemetry config and
//! the GitHub window. The access log and the metrics follow in
//! `specs/130-homepage-server/tasks.md`.

use std::path::PathBuf;

use axum::Router;
use axum::http::header;
use axum::routing::get;
use thunderforge_site::served_config::BrowserTelemetry;

pub mod config;
pub mod github;
mod headers;
pub mod lifecycle;
pub mod resilience;
mod site;

use github::Github;
use resilience::Limits;

/// What the public address needs to answer.
#[derive(Clone, Debug)]
pub struct AppState {
    pub static_dir: PathBuf,
    pub telemetry: BrowserTelemetry,
    pub limits: Limits,
    pub github: Github,
}

/// Everything the public address answers (`contracts/serving.md`).
///
/// The health check is outside the limits: a busy server is not a broken one.
/// So is the redirect, which the shared demo routes would answer with the
/// page; the homepage has always sent the address with the slash.
pub fn app(state: &AppState) -> Router {
    let site = site::router(&state.static_dir, &state.telemetry)
        .merge(site::compressed(github::router(state.github.clone())));
    Router::new()
        .route("/healthz", get(async || "ok\n"))
        .route(
            "/demo",
            get(async || {
                (
                    axum::http::StatusCode::MOVED_PERMANENTLY,
                    [(header::LOCATION, "/demo/")],
                )
            }),
        )
        .fallback_service(resilience::protect(site, state.limits))
        .layer(axum::middleware::from_fn_with_state(
            headers::Policies::new(&state.telemetry),
            headers::every_answer,
        ))
}
