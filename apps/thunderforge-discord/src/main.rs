//! `thunderforge-discord`: the Discord companion (spec 123).
//!
//! Connects to the instance's Postgres as the `thunderforge_discord` role and
//! to Discord as the operator's application, then relays until Discord closes
//! or the process is told to stop (Ctrl-C or SIGTERM). Configuration is flags
//! or environment; the bot token is read only here (FR-003).
//!
//! Telemetry: counters only, under the service name `thunderforge-discord`,
//! on by default like the server's (Constitution VII). `TELEMETRY=false` or
//! `OTEL_SDK_DISABLED=true` turns it off; `OTEL_EXPORTER_OTLP_ENDPOINT` (or
//! `OTEL_EXPORTER_OTLP_METRICS_ENDPOINT`) sends it elsewhere than the
//! project's endpoint.

use std::collections::HashMap;
use std::process::ExitCode;
use std::str::FromStr as _;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use opentelemetry::KeyValue;
use opentelemetry_otlp::{MetricExporter, WithExportConfig as _};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};
use sqlx::postgres::PgConnectOptions;
use thunderforge_discord::db::{COMPANION_ROLE, Db, Wakes};
use thunderforge_discord::relay::{self, Relay, RelayConfig};
use thunderforge_discord::twilight::TwilightGateway;
use thunderforge_telemetry_policy::PROJECT_TELEMETRY_ENDPOINT;
use tokio::sync::watch;
use twilight_model::id::Id;

/// The service name the companion's telemetry carries.
pub const SERVICE_NAME: &str = "thunderforge-discord";
const METRIC_INTERVAL: Duration = Duration::from_secs(60);
const EXPORT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Parser)]
#[command(
    name = "thunderforge-discord",
    version,
    about = "ThunderForge's Discord companion: connects a ThunderForge instance to Discord servers"
)]
struct Cli {
    /// The instance's Postgres, as a login role in `thunderforge_discord`.
    #[arg(long = "database-url", env = "DATABASE_URL", hide_env_values = true)]
    database_url: String,
    /// The Discord application's bot token.
    #[arg(long = "bot-token", env = "DISCORD_BOT_TOKEN", hide_env_values = true)]
    bot_token: String,
    /// The Discord application's id.
    #[arg(long = "application-id", env = "DISCORD_APPLICATION_ID")]
    application_id: String,
}

/// Where the companion's metrics go; `None` when telemetry is off.
fn metrics_endpoint(env: &HashMap<String, String>) -> Option<String> {
    let get = |k: &str| {
        env.get(k)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let off = |v: String| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "false" | "0" | "no" | "off"
        )
    };
    if get("TELEMETRY").is_some_and(off)
        || get("OTEL_SDK_DISABLED").is_some_and(|v| v.eq_ignore_ascii_case("true"))
    {
        return None;
    }
    if let Some(url) = get("OTEL_EXPORTER_OTLP_METRICS_ENDPOINT") {
        return Some(url);
    }
    let base =
        get("OTEL_EXPORTER_OTLP_ENDPOINT").unwrap_or_else(|| PROJECT_TELEMETRY_ENDPOINT.to_owned());
    Some(format!("{}/v1/metrics", base.trim_end_matches('/')))
}

/// Built by hand, no detectors: the service and its version only.
fn resource() -> Resource {
    Resource::builder_empty()
        .with_attributes([
            KeyValue::new("service.name", SERVICE_NAME),
            KeyValue::new("service.version", env!("CARGO_PKG_VERSION")),
        ])
        .build()
}

fn install_telemetry() -> Option<SdkMeterProvider> {
    let env: HashMap<String, String> = std::env::vars().collect();
    let endpoint = metrics_endpoint(&env)?;
    let exporter = MetricExporter::builder()
        .with_http()
        .with_endpoint(endpoint)
        .with_timeout(EXPORT_TIMEOUT)
        .build()
        .map_err(|e| tracing::warn!(error = %e, "telemetry is off: the metric exporter failed"))
        .ok()?;
    let provider = SdkMeterProvider::builder()
        .with_resource(resource())
        .with_reader(
            PeriodicReader::builder(exporter)
                .with_interval(METRIC_INTERVAL)
                .build(),
        )
        .build();
    opentelemetry::global::set_meter_provider(provider.clone());
    Some(provider)
}

async fn stopped() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(term) => term,
                Err(_) => {
                    let _ = ctrl_c.await;
                    return;
                }
            };
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let cli = Cli::parse();

    let Ok(application_id) = Id::from_str(cli.application_id.trim()) else {
        tracing::error!("DISCORD_APPLICATION_ID is not a Discord id");
        return ExitCode::FAILURE;
    };
    let options = match PgConnectOptions::from_str(&cli.database_url) {
        Ok(options) => options,
        Err(_) => {
            tracing::error!("DATABASE_URL is not a Postgres URL");
            return ExitCode::FAILURE;
        }
    };
    let db = match Db::connect(options.clone(), COMPANION_ROLE).await {
        Ok(db) => db,
        Err(e) => {
            tracing::error!(error = %e, "could not connect to the database as {COMPANION_ROLE}");
            return ExitCode::FAILURE;
        }
    };
    let telemetry = install_telemetry();

    let gateway = Arc::new(TwilightGateway::new(cli.bot_token, application_id));
    let relay = Arc::new(Relay::new(
        gateway.clone(),
        db.clone(),
        Wakes::default(),
        RelayConfig::default(),
    ));
    let (stop, stop_rx) = watch::channel(false);
    tracing::info!("the Discord companion is starting");
    tokio::select! {
        () = relay::run(relay, options, stop_rx) => {
            tracing::warn!("Discord closed the connection");
        }
        () = stopped() => {
            tracing::info!("stopping");
            let _ = stop.send(true);
        }
    }
    gateway.close(Duration::from_secs(5)).await;
    db.pool().close().await;
    if let Some(provider) = telemetry {
        let _ = provider.shutdown();
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn telemetry_is_on_by_default_and_goes_to_the_project() {
        assert_eq!(
            metrics_endpoint(&env(&[])).as_deref(),
            Some(format!("{PROJECT_TELEMETRY_ENDPOINT}/v1/metrics").as_str())
        );
    }

    #[test]
    fn telemetry_can_be_switched_off() {
        for v in ["false", "0", "no", "off", "FALSE"] {
            assert_eq!(metrics_endpoint(&env(&[("TELEMETRY", v)])), None, "{v}");
        }
        assert_eq!(
            metrics_endpoint(&env(&[("OTEL_SDK_DISABLED", "true")])),
            None
        );
    }

    #[test]
    fn telemetry_goes_where_the_operator_says() {
        assert_eq!(
            metrics_endpoint(&env(&[(
                "OTEL_EXPORTER_OTLP_ENDPOINT",
                "http://collector:4318/"
            )]))
            .as_deref(),
            Some("http://collector:4318/v1/metrics")
        );
        assert_eq!(
            metrics_endpoint(&env(&[
                ("OTEL_EXPORTER_OTLP_ENDPOINT", "http://collector:4318"),
                (
                    "OTEL_EXPORTER_OTLP_METRICS_ENDPOINT",
                    "http://metrics:4318/v1/metrics"
                ),
            ]))
            .as_deref(),
            Some("http://metrics:4318/v1/metrics")
        );
    }

    #[test]
    fn the_resource_says_only_the_service() {
        let resource = resource();
        assert_eq!(resource.len(), 2);
        assert!(thunderforge_telemetry_policy::SERVICE_NAMES.contains(&SERVICE_NAME));
    }
}
