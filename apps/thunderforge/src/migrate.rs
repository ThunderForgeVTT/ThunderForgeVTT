//! Spec 109: migrations at start, and the `thunderforge migrate` subcommand.

/// Spec 109: what the binary can do besides serve.
#[derive(clap::Subcommand, Debug)]
pub enum Command {
    /// Bring the database's schema up to date (baselining a database Diesel
    /// migrated), then exit. The server does the same at start.
    Migrate {
        /// Write nothing; exit 1 if any migration is pending.
        #[arg(long)]
        check: bool,
    },
}

/// Bring the schema up to date, as every start does. Returns true when the
/// process should exit instead of serving (`thunderforge migrate`); exits
/// the process itself on a failed migration or a `--check`: an operator
/// running either needs the exit status, and nothing has started yet.
#[allow(clippy::exit)]
pub async fn before_serving(database_url: &str, command: Option<&Command>) -> bool {
    if let Some(Command::Migrate { check: true }) = command {
        std::process::exit(check(database_url).await);
    }
    // Spec 127 US7: a database that is still starting (or briefly away) is
    // waited for with backoff, up to `THUNDERFORGE_DB_STARTUP_WAIT_SECS`,
    // instead of the first refused connection ending the process. Past the
    // window, or on a signal, the exit is non-zero and names the cause.
    {
        use sqlx::Connection as _;
        use thunderforge_server::resilience::shutdown::{
            ShutdownToken, startup_wait, wait_for_database,
        };
        let reached = wait_for_database(startup_wait(), ShutdownToken::global(), || async {
            sqlx::PgConnection::connect(database_url)
                .await?
                .close()
                .await
        })
        .await;
        if let Err(err) = reached {
            eprintln!("startup: {err}");
            tracing::error!("startup: {err}");
            std::process::exit(1);
        }
    }
    match thunderforge_server::db::baseline::migrate_url(database_url).await {
        Ok(lines) => eprintln!("{lines}"),
        Err(err) => {
            eprintln!("migrations: {err}");
            std::process::exit(1);
        }
    }
    matches!(command, Some(Command::Migrate { .. }))
}

/// `thunderforge migrate --check`: 0 when nothing is pending, 1 otherwise.
pub async fn check(database_url: &str) -> i32 {
    use sqlx::Connection as _;
    let pending = async {
        let mut conn = sqlx::PgConnection::connect(database_url).await?;
        thunderforge_server::db::baseline::pending(&mut conn, &thunderforge_server::db::MIGRATOR)
            .await
            .map_err(|e| sqlx::Error::Protocol(e.to_string()))
    }
    .await;
    match pending {
        Ok(versions) if versions.is_empty() => {
            eprintln!("migrations: up to date");
            0
        }
        Ok(versions) => {
            eprintln!("migrations: {} pending: {versions:?}", versions.len());
            1
        }
        Err(err) => {
            eprintln!("migrations: {err}");
            1
        }
    }
}
