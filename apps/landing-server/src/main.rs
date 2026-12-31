//! `thunderforge-landing-server`: the settings, the log, the listener and the
//! signals. Everything else is in the library.

use std::error::Error;
use std::process::ExitCode;

use axum::serve::Listener as _;
use clap::Parser as _;
use thunderforge_landing_server::access_log::AccessLog;
use thunderforge_landing_server::config::{Config, Flags};
use thunderforge_landing_server::github::Github;
use thunderforge_landing_server::metrics::{self, Counted, Metrics};
use thunderforge_landing_server::resilience::{Limits, install_panic_hook};
use thunderforge_landing_server::{AppState, app, lifecycle};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let flags = Flags::parse();
    // Standard output is the access log's (contracts/log-and-metrics.md).
    tracing_subscriber::fmt()
        .json()
        .with_writer(std::io::stderr)
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    install_panic_hook();

    match run(flags).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "stopped");
            ExitCode::FAILURE
        }
    }
}

async fn run(flags: Flags) -> Result<(), Box<dyn Error>> {
    let (config, warnings) = Config::read(flags, |name| std::env::var(name).ok())?;
    for warning in warnings {
        tracing::warn!("{warning}");
    }
    lifecycle::check_site(&config.static_dir)?;

    let metrics = Metrics::new()?;
    let state = AppState {
        static_dir: config.static_dir,
        telemetry: config.telemetry,
        limits: Limits::default(),
        github: Github::start(&config.github_api, config.github_login, &metrics)?,
        metrics,
        access_log: AccessLog::stdout(),
    };
    // Both addresses first: a server nobody can watch must not start either.
    let listener = Counted::new(lifecycle::listen(config.listen).await?, &state.metrics);
    let private = lifecycle::listen(config.metrics_listen).await?;
    tracing::info!(
        listen = %listener.local_addr()?,
        metrics = %private.local_addr()?,
        "listening"
    );
    // Answers while the last requests finish, and ends with the process.
    tokio::spawn(axum::serve(private, metrics::router(&state)).into_future());
    lifecycle::serve(
        listener,
        app(&state),
        asked_to_stop(),
        lifecycle::FINISH_WITHIN,
    )
    .await?;
    Ok(())
}

/// Kubernetes stops a pod with SIGTERM; a terminal stops it with Ctrl-C.
async fn asked_to_stop() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut term) => {
                term.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
    tracing::info!("shutting down");
}
