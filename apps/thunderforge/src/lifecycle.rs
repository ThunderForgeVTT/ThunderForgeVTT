//! Spec 127 US7: how the server stops, and what a startup failure does.
//!
//! On SIGTERM or Ctrl-C the process's [`ShutdownToken`] is cancelled: the
//! listener stops accepting, requests in flight finish, every socket closes
//! itself with 1012, the supervised loops stop and telemetry is flushed,
//! all within 20 s (contracts/probes.md).

use thunderforge_server::resilience::shutdown::ShutdownToken;

/// Serve `app` on `listener` until the token is cancelled, then drain.
pub async fn serve<G: Send + 'static>(
    listener: tokio::net::TcpListener,
    app: axum::Router,
    telemetry_guard: Option<G>,
) {
    // Spec 127 US7 (contracts/probes.md): on the signal, stop accepting,
    // let in-flight requests finish, close sockets with 1012 (each does so
    // itself, on the token), stop the loops, flush telemetry, and be gone
    // within 20 s whatever is still running.
    let token = ShutdownToken::global();
    let serving = axum::serve(listener, app).with_graceful_shutdown(token.cancelled());
    let deadline = async {
        token.cancelled().await;
        tokio::time::sleep(SHUTDOWN_DEADLINE).await;
    };
    let signalled = tokio::time::Instant::now();
    let drain = async {
        // Returns once the signal has come and every request in flight has
        // answered (or the deadline below cuts it short).
        if let Err(err) = serving.await {
            tracing::error!(error = %err, "the server stopped with an error");
        }
        while thunderforge_server::graphql::subscription_metrics::SOCKETS_OPEN
            .load(std::sync::atomic::Ordering::Relaxed)
            > 0
        {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    };
    tokio::select! {
        () = drain => {}
        () = deadline => tracing::warn!("shutdown deadline passed with work still running; exiting"),
    }
    thunderforge_server::resilience::supervisor::Supervisor::global().stop_all();
    tracing::info!(
        elapsed_ms = signalled.elapsed().as_millis() as u64,
        "server stopped; flushing telemetry"
    );

    // Spec 086: flush what is queued, off the async workers, since the
    // providers' shutdown waits on their export threads. Bounded, so a
    // collector that does not answer cannot hold the exit.
    if let Some(installed) = telemetry_guard {
        let flush = tokio::task::spawn_blocking(move || drop(installed));
        let _ = tokio::time::timeout(TELEMETRY_FLUSH, flush).await;
    }
}

/// Spec 127 US7: from the signal to the process gone, at most 20 s: the
/// deadline for requests and sockets, then the telemetry flush.
const SHUTDOWN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(15);
const TELEMETRY_FLUSH: std::time::Duration = std::time::Duration::from_secs(4);

/// Spec 127 US7: a startup step that cannot be done is a line in the log
/// and a non-zero exit, never a panic.
#[allow(clippy::exit)]
pub fn fatal(message: &str) -> ! {
    tracing::error!("{message}");
    eprintln!("[Server] ❌ {message}");
    std::process::exit(1);
}

pub async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("signal received, starting graceful shutdown");
}
