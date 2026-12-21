// async-graphql's MergedObject-generated resolve_field()/find_entity()
// dispatch nests one level deeper per merged Query/Mutation root member
// (see graphql.rs's QueryRoot/MutationRoot). Spec 015's ModerationQuery/
// ModerationMutation pushed this past the compiler's default 128-deep
// type-layout recursion limit — only surfaces in a full `cargo run`/
// release build that actually instantiates the live AppSchema, NOT in
// `cargo check`/`cargo test` (see docs/adrs/20260823-043-*.md's
// implementation notes). Raise, don't work around — every future merged
// query/mutation module will need this headroom too.
#![recursion_limit = "512"]

mod cli; // Spec 109: the command line, split out of this file
mod mcp_mount; // Spec 107: AI assistants through MCP
/// Spec 107 T021: no read tool reaches a world outside the grant.
#[cfg(test)]
mod mcp_reach_honesty_tests;
/// Spec 107 T041: the merged schema holds to the assistant surface.
#[cfg(test)]
mod mcp_surface_tests;
/// Spec 107 T046: an assistant's write is refused as a person's would be.
#[cfg(test)]
mod mcp_write_refusals_tests;
mod migrate; // Spec 109: migrations at start, and `thunderforge migrate`
/// Spec 051 T074: the merged schema's root fields, packs' included, are each
/// gated against a paused world or say why not.
#[cfg(test)]
mod play_pause_surface_tests;
mod schema_roots;
mod system_packs; // Spec 032 FR-029: which packs are linked, and nothing more
mod telemetry; // Spec 086: the server's own telemetry

use crate::schema_roots::{AppMutationRoot, AppQueryRoot, AppSchema};
use async_graphql::Schema;
use async_graphql::http::{ALL_WEBSOCKET_PROTOCOLS, GraphQLPlaygroundConfig, playground_source};
use async_graphql_axum::{GraphQLProtocol, GraphQLRequest, GraphQLResponse};
use axum::{
    Extension, Router,
    extract::{DefaultBodyLimit, State, WebSocketUpgrade},
    http::StatusCode,
    middleware::{from_fn, from_fn_with_state},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose};
use clap::Parser;
use std::net::SocketAddr;
use thunderforge_server::config::{Config, Directories};
use thunderforge_server::graphql::SubscriptionRoot;
use thunderforge_server::state::AppState;
use tokio::sync::broadcast;
use tower_cookies::{CookieManagerLayer, Key};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::cors::{Any, CorsLayer};
use tracing_subscriber::{Registry, util::SubscriberInitExt};

async fn graphql_playground() -> impl IntoResponse {
    Html(playground_source(
        GraphQLPlaygroundConfig::new("/api/graphql").subscription_endpoint("/api/ws"),
    ))
}

async fn graphql_handler(
    Extension(schema): Extension<AppSchema>,
    Extension(auth_user): Extension<thunderforge_server::auth_middleware::AuthenticatedUser>,
    headers: axum::http::HeaderMap,
    req: GraphQLRequest,
) -> GraphQLResponse {
    // Spec 048 FR-038b: the newest world event the client has applied, so a
    // refused use of unadopted content can tell a stale client from one that
    // was never sent the piece.
    use thunderforge_server::staged_content::report::{LAST_EVENT_HEADER, LastEvent};
    let last_event = LastEvent::from_header(
        headers
            .get(LAST_EVENT_HEADER)
            .and_then(|value| value.to_str().ok()),
    );
    // Spec 105 (R6): a Game Master may read a world as one of its members.
    // Whether it is honoured is decided per world, by `viewer_for`.
    use thunderforge_server::auth::viewer::{VIEW_AS_HEADER, ViewAsRequest};
    let view_as = ViewAsRequest::from_header(
        headers
            .get(VIEW_AS_HEADER)
            .and_then(|value| value.to_str().ok()),
    );
    schema
        .execute(
            req.into_inner()
                .data(auth_user)
                .data(last_event)
                .data(view_as),
        )
        .await
        .into()
}

/// Spec 015 (FR-002): the ONLY GraphQL entry point reachable without an
/// authenticated session — `/api/graphql` itself is wrapped in
/// `require_authenticated_user` at the router-layer (below), before any
/// resolver's own auth logic ever runs, so `submitTakedownNotice`'s
/// resolver-level "no auth required" was previously unreachable in
/// practice. No `AuthenticatedUser` is inserted into the execution
/// context here; every resolver OTHER than the explicitly-public ones
/// (which never call `authenticated_user(ctx)`) still fails cleanly with
/// "Authentication required" if invoked through this route — this is not
/// a broader bypass, it just removes the transport-level all-or-nothing
/// gate for the operations that must be reachable without an account:
/// `submitTakedownNotice` (spec 015), `sharedCollection` (ADR-070), and
/// `sharedAbility`, `sharedItem` and `sharedActor` (ADR-071).
async fn graphql_public_handler(
    Extension(schema): Extension<AppSchema>,
    Extension(signed_in): Extension<thunderforge_server::graphql::anonymous::SignedInCaller>,
    headers: axum::http::HeaderMap,
    req: GraphQLRequest,
) -> GraphQLResponse {
    // Spec 026 (FR-009c) and ADR-071: the four anonymous share reads are rate
    // limited, and this is the only layer that can see who the caller is — the
    // resolver has headers nowhere. Derived with the same `client_ip` the auth
    // limiter uses, so the two cannot disagree about who somebody is.
    let caller = thunderforge_server::graphql::anonymous::AnonymousCaller(
        thunderforge_server::auth_middleware::client_ip(&headers),
    );
    schema
        .execute(req.into_inner().data(caller).data(signed_in))
        .await
        .into()
}

async fn graphql_ws_handler(
    Extension(schema): Extension<AppSchema>, // Changed from State to Extension
    Extension(auth_user): Extension<thunderforge_server::auth_middleware::AuthenticatedUser>,
    protocol: GraphQLProtocol,
    ws: WebSocketUpgrade,
) -> Response {
    ws.protocols(ALL_WEBSOCKET_PROTOCOLS)
        .on_upgrade(move |socket| {
            // Counting, the caller and the idle timeout live in the server
            // crate, where they are tested; see `graphql::websocket`.
            thunderforge_server::graphql::websocket::serve_upgraded(
                socket, schema, protocol, auth_user,
            )
        })
}

/// Liveness probe endpoint.
async fn liveness_handler() -> impl IntoResponse {
    StatusCode::OK
}

/// Readiness probe endpoint.
async fn readiness_handler(State(state): State<AppState>) -> impl IntoResponse {
    // Check database connection
    match sqlx::query("SELECT 1").execute(&state.pg).await {
        Ok(_) => StatusCode::OK,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[derive(serde::Serialize)]
struct ServiceStatus {
    key: &'static str,
    up: bool,
    latency_ms: u128,
}

#[derive(serde::Serialize)]
struct StatusPageResponse {
    services: Vec<ServiceStatus>,
}

/// Public, unauthenticated status snapshot backing the frontend's `/status`
/// page. Deliberately reports only a stable `key` per subsystem (never a
/// real hostname, image tag, or connection string) — the page itself has
/// no auth gate, so nothing here should help an anonymous visitor map the
/// deployment's real infrastructure.
async fn status_handler(State(state): State<AppState>) -> impl IntoResponse {
    let db_start = std::time::Instant::now();
    let db_up = sqlx::query("SELECT 1").execute(&state.pg).await.is_ok();
    let db_latency_ms = db_start.elapsed().as_millis();

    let storage_start = std::time::Instant::now();
    let rustfs_cfg = thunderforge_server::storage::rustfs::RustFsConfig::from_env();
    let storage_up = thunderforge_server::storage::rustfs::health_check(&rustfs_cfg)
        .await
        .is_ok();
    let storage_latency_ms = storage_start.elapsed().as_millis();

    axum::Json(StatusPageResponse {
        services: vec![
            ServiceStatus {
                key: "core",
                up: true,
                latency_ms: 0,
            },
            ServiceStatus {
                key: "database",
                up: db_up,
                latency_ms: db_latency_ms,
            },
            ServiceStatus {
                key: "storage",
                up: storage_up,
                latency_ms: storage_latency_ms,
            },
        ],
    })
}

/// Spec 024 (FR-004, FR-005), ADR-047: which `SessionAdjudicator`
/// implementation `CRUCIBLE_MODE`/`CRUCIBLE_ENDPOINT` resolve to — the pure,
/// testable half of adjudicator selection (see T016, quickstart.md §3).
/// `mode` unset/`"local"` (the default, zero-config path every self-hosted
/// deployment gets — SC-001) resolves to `Local`. `"remote"` requires a
/// valid `endpoint` and resolves to `Remote`. Any other `mode`, or
/// `"remote"` with a missing/malformed `endpoint`, is an `Err` naming the
/// problem — this function never exits the process itself; `build_adjudicator`
/// (below) is the impure wrapper that does that (SC-003).
enum CrucibleModeChoice {
    Local,
    Remote(reqwest::Url),
}

fn resolve_crucible_mode(
    mode: Option<&str>,
    endpoint: Option<&str>,
) -> Result<CrucibleModeChoice, String> {
    match mode.unwrap_or("local") {
        "local" => Ok(CrucibleModeChoice::Local),
        "remote" => {
            let endpoint = endpoint.ok_or_else(|| {
                "CRUCIBLE_MODE=remote requires CRUCIBLE_ENDPOINT to be set".to_string()
            })?;
            let url = reqwest::Url::parse(endpoint).map_err(|err| {
                format!("CRUCIBLE_ENDPOINT is not a valid URL ({endpoint:?}): {err}")
            })?;
            Ok(CrucibleModeChoice::Remote(url))
        }
        other => Err(format!(
            "Unrecognized CRUCIBLE_MODE {other:?} — accepted values are \"local\" or \"remote\""
        )),
    }
}

/// Reads `CRUCIBLE_MODE`/`CRUCIBLE_ENDPOINT`, resolves them via
/// [`resolve_crucible_mode`], and constructs the corresponding
/// `SessionAdjudicator` — or exits the process immediately with a clear
/// error (SC-003), before the server begins accepting connections, per
/// research.md §4's fail-fast-at-boot convention.
fn build_adjudicator() -> std::sync::Arc<dyn thunderforge_crucible::SessionAdjudicator + Send + Sync>
{
    let mode = std::env::var("CRUCIBLE_MODE").ok();
    let endpoint = std::env::var("CRUCIBLE_ENDPOINT").ok();

    match resolve_crucible_mode(mode.as_deref(), endpoint.as_deref()) {
        Ok(CrucibleModeChoice::Local) => {
            std::sync::Arc::new(thunderforge_crucible::local::LocalAdjudicator)
        }
        Ok(CrucibleModeChoice::Remote(url)) => {
            std::sync::Arc::new(thunderforge_crucible::remote::RemoteAdjudicator::new(url))
        }
        Err(message) => {
            // The one place `clippy::exit` is meant to permit: this runs at
            // boot, before the listener is bound, so there is no request to
            // fail and no connection to drop. A misconfigured adjudicator
            // must stop the process here rather than surface as a confusing
            // failure at somebody's table (SC-003).
            #[allow(clippy::exit)]
            {
                eprintln!("[Server] {message} — exiting.");
                std::process::exit(1);
            }
        }
    }
}

/// Stack per async worker thread.
///
/// # Why this is set explicitly, and why it is this large
///
/// async-graphql's `MergedObject` generates field dispatch that nests one
/// frame deeper per merged root member, and `apps/thunderforge/src/schema_roots.rs`
/// wraps the server's own roots in another `MergedObject` so that each system
/// pack can contribute its queries and mutations. That is the design — a pack
/// owns its own GraphQL (spec 032, ADR-063) — and it costs a level of nesting
/// on *every* field resolution.
///
/// Tokio's default worker stack is 2 MiB, and the first pack to be merged in
/// pushed the deepest resolver path past it. The symptom is the worst kind:
/// `thread 'tokio-rt-worker' has overflowed its stack / fatal runtime error`,
/// the process aborts with no panic and no graceful shutdown, and every
/// in-flight request dies with connection-refused. It took a bisect to find,
/// because an aborted process leaves nothing behind that looks like a bug.
///
/// `main.rs` already carried `#![recursion_limit = "512"]` for the *compile*
/// side of exactly this — the type-layout recursion the same nesting causes.
/// This is that same fact costing runtime stack rather than compiler depth,
/// and it needs its own budget.
///
/// 8 MiB matches the default main-thread stack on Linux, so a worker is no
/// more constrained than the thread `main` runs on. It is virtual address
/// space reserved per worker, committed only as touched, so the cost of the
/// headroom is close to nothing.
const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

fn main() {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(WORKER_STACK_BYTES)
        .build()
        .expect("failed to build the async runtime")
        .block_on(run());
}

async fn run() {
    dotenvy::dotenv().ok();
    let cli = cli::Cli::parse();

    // Spec 109 (contracts §1–§2): migrations run here, before anything
    // touches the database, and no longer from the container entrypoint.
    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set in .env");
    if migrate::before_serving(&database_url, cli.command.as_ref()).await {
        return;
    }

    let mut config = Config::from_env();
    if let Some(data_path) = cli.data_path {
        config.data_path = data_path;
    }

    let mut directories = Directories::from(String::from(&config.data_path));
    if let Some(static_dir) = cli.static_dir {
        directories = directories.with_static_files(static_dir);
    }
    if let Some(demo_dir) = cli.demo_dir {
        directories = directories.with_demo_files(demo_dir);
    }
    directories.create_if_not_present();

    // Use 10000 buffer size for broadcast channel to allow backpressure handling
    // Per-world channels rather than one for the whole process. See
    // `thunderforge_pg_sockets::router` for the measurement that motivated it.
    let world_events: thunderforge_pg_sockets::SharedWorldRouter<_> =
        std::sync::Arc::new(thunderforge_pg_sockets::WorldRouter::new());
    let (presence_sender, _) = broadcast::channel(10000); // Phase 4.9.B.3: Presence changes
    let presence = std::sync::Arc::new(thunderforge_presence::PresenceRegistry::new());

    let key = Key::from(&general_purpose::STANDARD.decode(&config.secret).unwrap());

    // Sized on purpose, because the default is a number nobody chose.
    //
    // This used to take a pool library's default maximum of **10** — a
    // figure unrelated to this workload, where a single busy world can put a
    // hundred queries in flight at once. A few connections are kept warm
    // (`min_idle`) so early requests do not each pay for a handshake, and a
    // checkout fails in seconds rather than half a minute: a request that
    // cannot get a connection is already in trouble, and making it wait
    // turns a small capacity problem into a timeout cascade whose cause has
    // long since scrolled away.
    //
    // The rules live in `thunderforge_pg::pool` so they can be tested as
    // rules; this is only the wiring.
    let sizing = thunderforge_pg::pool_sizing_from_env();
    let pg = thunderforge_server::db::pool_options(&sizing)
        .connect_lazy(&database_url)
        .expect("Failed to create the database pool.");

    eprintln!(
        "[Server] 🗄️  Database pool: max_size={} min_idle={} connection_timeout={}s",
        sizing.max_size, sizing.min_idle, sizing.connection_timeout_secs
    );

    // Spec 024, ADR-047: which `SessionAdjudicator` to use, read once at
    // startup — mirrors the `DATABASE_URL` fail-fast-at-boot convention
    // above (research.md §4) rather than validating lazily on first use.
    let adjudicator = build_adjudicator();

    // Spec 086: the instance id is minted whatever `TELEMETRY` says (FR-007),
    // and the tier is decided once, by `tier_for`, in the settings.
    let telemetry_settings = telemetry::TelemetrySettings::from_env();
    let instance_id = async {
        let mut conn = pg.acquire().await.map_err(|e| e.to_string())?;
        thunderforge_server::telemetry::instance_id::ensure_instance_id_pg(&mut conn)
            .await
            .map_err(|e| e.to_string())
    }
    .await
    .unwrap_or_else(|err| {
        eprintln!("[Server] ⚠️  Could not read the telemetry instance id: {err}");
        String::new()
    });
    let telemetry_status = std::sync::Arc::new(telemetry_settings.status(&instance_id));

    // The registry waits for the instance id, because the providers' resource
    // carries it. Nothing above logs through `tracing`. Off builds nothing.
    let telemetry_env: std::collections::HashMap<String, String> = std::env::vars().collect();
    let telemetry_plan =
        telemetry::install::plan(&telemetry_settings, &instance_id, &telemetry_env);
    let telemetry_guard =
        telemetry::install::install(telemetry_plan.as_ref(), telemetry::install::Sink::Otlp);
    if let Some(installed) = &telemetry_guard {
        installed.set_global();
        let meter = opentelemetry::global::meter("thunderforge");
        thunderforge_server::telemetry::instruments::register(&meter);
        thunderforge_server::telemetry::pool_events::observe_sqlx_pool(&meter, pg.clone());
    }
    let telemetry_layers = telemetry_guard
        .as_ref()
        .map(|installed| installed.layers::<Registry>());

    // Spec 086: the OTel spans pass the filter and print nothing (SC-001).
    telemetry::bunyan::subscriber(
        telemetry_layers,
        telemetry::bunyan::env_filter(),
        std::io::stdout,
    )
    .init();
    // FR-008: once, after the exporter decision, so an operator reading the
    // log is told where telemetry goes before anything is sent.
    tracing::info!(
        "{}",
        telemetry::startup_line::startup_line(&telemetry_status)
    );

    let app_state = AppState {
        config,
        directories: directories.clone(),
        world_events: world_events.clone(),
        presence_sender: presence_sender.clone(),
        presence: presence.clone(),
        key,
        pg: pg.clone(),
        adjudicator,
        // Spec 040 US4: no pinned transport. The mail settings are resolved
        // per send, so an operator correcting an SMTP host does not restart.
        mail: thunderforge_server::mail::MailSeam::from_settings(),
        // Spec 037: nothing held here either. The destination and the
        // application are read for each attempt, so configuring feedback takes
        // effect without a restart.
        feedback: thunderforge_server::feedback::FeedbackSeam::from_settings(),
        telemetry: telemetry_status.clone(),
        // Spec 088 (US2): read once. Nothing here can stop the server.
        base_maps: std::sync::Arc::new(
            thunderforge_server::base_maps::BaseMaps::load(
                cli.base_maps_dir.as_deref().map(std::path::Path::new),
            )
            .with_default(cli.base_maps_default.as_deref()),
        ),
        image_generation: std::sync::Arc::default(),
        // Spec 118 / ADR-125: sessions are sealed under MASTER_KEY, its own
        // secret. Without one, D&D Beyond sign-ins cannot be stored; public
        // characters still import.
        dndbeyond: std::sync::Arc::new(thunderforge_server::dndbeyond::Hub::default().with_sealer(
            match thunderforge_server::secret_sealer::MbrSealer::from_env() {
                Ok(sealer) => sealer,
                Err(why) => {
                    tracing::warn!("{why}: D&D Beyond sign-ins cannot be stored");
                    None
                }
            },
        )),
        // Spec 124 (R1): forgotten when a connection ends, by the listener
        // below for every process's endings.
        assistant_grants: std::sync::Arc::default(),
    };

    // Materialize any OAUTH_*-env-var-configured provider instances (ADR-041)
    // before the app starts accepting connections, so the sign-in screen's
    // first load already reflects them.
    eprintln!("[Server] 🚀 Materializing environment-configured OAuth providers");
    if let Err(err) = thunderforge_server::admin::materialize_env_oauth_providers(&pg).await {
        eprintln!("[Server] ⚠️  Failed to materialize env-configured OAuth providers: {err}");
    }

    // Spec 115 / ADR-124: the telemetry admin switch's gate follows its
    // setting, now and every minute, so other replicas follow a change.
    thunderforge_server::telemetry::gate::spawn_follower(app_state.clone());

    // Spawn the PostgreSQL LISTEN background task. Its one connection also
    // hears the Discord companion's requests and wakes their adjudication
    // loop (spec 123), which refuses everything while the flag is off.
    eprintln!("[Server] 🚀 Starting PostgreSQL LISTEN background task");
    let discord_requests = std::sync::Arc::new(tokio::sync::Notify::new());
    thunderforge_server::network::spawn_listen_task(
        pg.clone(),
        world_events,
        app_state.assistant_grants.clone(),
        discord_requests.clone(),
    );
    thunderforge_server::discord::requests::spawn_adjudicator(app_state.clone(), discord_requests);

    // Drop presence for worlds everyone has left.
    //
    // `in_world` prunes people whenever somebody asks about a world, but a
    // world nobody asks about again would hold its map forever. Own task, own
    // schedule, deliberately far off any hot path: this walks every shard, and
    // the event router established at some cost that an all-shards scan does
    // not belong on the delivery path.
    {
        let presence = presence.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                let dropped = presence.sweep(std::time::Instant::now());
                if dropped > 0 {
                    eprintln!("[Presence] 🧹 Released {dropped} empty world(s)");
                }
            }
        });
    }

    // Spec 034 (T005, FR-036c): report a missing `git` at startup rather than
    // when a Game Master first tries to connect a repository.
    //
    // This is the server's first external binary dependency, and there is no
    // Dockerfile in this repository recording it — so the failure mode without
    // this check is a feature that looks configured, offers a connect button,
    // and fails on the first synchronisation with an error nobody can act on.
    // Said once, at startup, to the operator who can actually fix it.
    //
    // Deliberately not fatal. Every other part of the product works without
    // `git`, and refusing to boot over an optional feature's missing
    // prerequisite would take a whole instance down to disable one card.
    if thunderforge_server::lore_sync::git::git_is_available() {
        eprintln!("[Server] ✅ git is available — lore repository sync can run");
    } else {
        eprintln!(
            "[Server] ⚠️  git was not found on PATH. Lore repository synchronisation \
             (spec 034) will report itself unconfigured and offer nothing to connect. \
             Install git to enable it; everything else is unaffected."
        );
    }

    // Spec 034 (FR-036g): this deployment's stable identity, generated on first
    // launch. Read at startup rather than lazily so that a fresh instance has
    // one before anything can want it, and so a database that cannot produce
    // one is a loud startup problem rather than a confusing failure later.
    let identity = async {
        let mut conn = app_state.pg.acquire().await.map_err(|e| e.to_string())?;
        thunderforge_server::instance_identity::instance_id_pg(&mut conn).await
    }
    .await;
    match identity {
        Ok(id) => eprintln!("[Server] 🪪 Instance identity {id}"),
        Err(e) => eprintln!("[Server] ⚠️  Could not establish an instance identity: {e}"),
    }

    // Spec 034 (T030): lore repository synchronisation. Owns its own schedule
    // and stays off every hot path, like the tasks below it.
    //
    // Spawned unconditionally even when no application is registered: with no
    // connections it selects nothing and costs one indexed query every thirty
    // seconds. Gating the spawn on configuration would mean an operator who
    // configures the feature has to restart to use it, which is a worse
    // trade than a query that finds no rows.
    eprintln!("[Server] 🚀 Starting lore repository sync task");
    thunderforge_server::lore_sync::schedule::spawn_lore_sync_task(app_state.clone());

    // Spec 040 US4 (FR-013 – FR-017): the outbox sender. Spawned
    // unconditionally, like the lore sync task above and for the same reason:
    // with no mail configured it releases nothing and selects nothing, at the
    // cost of one indexed query every fifteen seconds, and an operator who
    // configures mail does not have to restart to use it.
    eprintln!("[Server] 🚀 Starting mail outbox sender task");
    thunderforge_server::mail::schedule::spawn_mail_task(app_state.clone());

    // Spec 037 (FR-017 – FR-019): the feedback delivery pass, beside the two
    // above and unconditional for the same reason. It also carries the
    // retention sweep and US5's issue-state refresh, so there is one schedule
    // for the feature rather than three.
    eprintln!("[Server] 🚀 Starting feedback delivery task");
    thunderforge_server::feedback::schedule::spawn_feedback_delivery_task(app_state.clone());

    // Spec 039 US7: the account-standing backstop. Opens windows the strike
    // path missed, closes ones whose strikes aged out, and ends the ones that
    // are due and set to end without a person. The mechanism is the strike
    // path and the admin view; this is what catches the rest.
    eprintln!("[Server] 🚀 Starting account standing task");
    thunderforge_server::moderation::standing::spawn_standing_task(app_state.clone());

    // Spawn the presence listener task (Phase 4.9.B.3)
    eprintln!("[Server] 🚀 Starting presence listener task");
    thunderforge_server::network::spawn_presence_listener_task(presence_sender);

    // Spawn the session cleanup task (Phase 4.9.B.2)
    eprintln!("[Server] 🚀 Starting session cleanup task");
    thunderforge_server::session::spawn_session_cleanup_task(app_state.pg.clone());
    // Spec 107: idle assistant connections end; old call records go.
    thunderforge_server::mcp::ending::spawn_sweeper(app_state.pg.clone());
    // Spec 112: picture jobs nobody is making end; unused pictures expire.
    thunderforge_server::image_generation::spawn_background(app_state.clone());
    // Spec 118: D&D Beyond import jobs; and say so when row-level security
    // is off for this connection's role (ADR-125 section 4).
    thunderforge_server::dndbeyond::spawn_background(app_state.clone());
    thunderforge_server::db_role::warn_if_row_security_is_skipped(&app_state.pg).await;

    // Spec 028 T125: fill in `content_hash` for assets written before the
    // column existed. Paced deliberately and allowed to take as long as it
    // takes — a NULL hash already means "the client must fetch this", so
    // the system is correct the whole time this is unfinished, merely
    // wasteful. Nothing waits on it.
    eprintln!("[Server] 🚀 Starting canvas asset content-hash backfill task");
    thunderforge_server::storage::backfill::spawn_content_hash_backfill_task(app_state.clone());

    let schema = Schema::build(
        AppQueryRoot::default(),
        AppMutationRoot::default(),
        SubscriptionRoot,
    )
    .data(app_state.clone())
    // Spec 107: `aiAssisted` on a list's items, read in one query.
    .data(thunderforge_server::mcp::ai_tag::loader(app_state.clone()))
    // Spec 112 US5: which images were generated, batched per response.
    .data(thunderforge_server::image_generation::provenance::loader(
        app_state.clone(),
    ))
    .extension(thunderforge_server::telemetry::graphql_extension::GraphQLTelemetry::installed())
    // Spec 105 (R6): a request that sees the world as a player changes nothing.
    .extension(thunderforge_server::auth::viewer::ViewAsGuard)
    // Spec 107: a person's own edit to AI-assisted content joins its tag.
    .extension(thunderforge_server::mcp::provenance_extension::HumanEdits)
    .finish();

    thunderforge_server::auth::ensure_admin_bootstrap_code(&app_state)
        .await
        .expect("Failed to initialize bootstrap admin setup state");
    // The way back in for a sole administrator who has lost their second
    // factor and their recovery codes. A no-op unless the operator asked for
    // it through the environment, and never fatal.
    thunderforge_server::auth::apply_startup_second_factor_reset(&app_state).await;
    thunderforge_server::admin::ensure_admin_defaults(&app_state)
        .await
        .expect("Failed to initialize admin configuration state");
    // Spec 039 FR-016 / ADR-076: archive this build's legal document versions
    // **before the server serves**. An attestation names a version, and the
    // guarantee that it always resolves to the words agreed to is this
    // ordering rather than anything on the write path.
    //
    // Fatal on failure, unlike the RustFS bootstrap below: an instance that
    // could not archive its terms would accept publishes naming a version it
    // has no record of, which is the one state the attestation must not have.
    thunderforge_server::legal::ensure_terms_versions_recorded(&app_state)
        .await
        .expect("Failed to archive the legal document versions");

    // Spec 002 (FR-020): bootstrap the RustFS bucket so `docker compose
    // up` + this one command is the whole local-dev provisioning story,
    // no manual bucket-creation step. Non-fatal: a server started before
    // RustFS is reachable (or in a deployment without asset storage
    // configured yet) should still come up; the first asset write will
    // surface a clear storage error instead.
    {
        let rustfs_cfg = thunderforge_server::storage::rustfs::RustFsConfig::from_env();
        if let Err(e) = thunderforge_server::storage::rustfs::ensure_bucket(&rustfs_cfg).await {
            eprintln!(
                "[Server] ⚠️  RustFS bucket bootstrap failed (asset uploads will fail until this is resolved): {e}"
            );
        }
    }

    let world_router = thunderforge_server::world::router().route_layer(from_fn_with_state(
        app_state.clone(),
        thunderforge_server::auth_middleware::require_authenticated_user,
    ));
    let user_router = thunderforge_server::users::router().route_layer(from_fn_with_state(
        app_state.clone(),
        thunderforge_server::auth_middleware::require_authenticated_user,
    ));
    // Spec 039 FR-031: the download is one of the two things a disabled account
    // may still do, so it is the one user route that admits one.
    let user_export_router =
        thunderforge_server::users::export_router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user_even_if_disabled,
        ));
    let map_import_router =
        thunderforge_server::map_import::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));
    let canvas_assets_router =
        thunderforge_server::assets_serve::canvas::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));
    let lore_assets_router =
        thunderforge_server::assets_serve::lore::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));
    let actor_assets_router =
        thunderforge_server::assets_serve::actor::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));
    // Spec 037 US2: a submission's own attachments, readable by the person who
    // filed it or by an administrator triaging it.
    let feedback_assets_router =
        thunderforge_server::assets_serve::feedback::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));
    // Spec 048 FR-043b: an uploaded sheet, for the player who brought it and
    // the GM of a world where it was applied.
    let sheet_file_router =
        thunderforge_server::sheet_import::route::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));
    // Spec 105 (FR-034, FR-035): a world's images. No signed-in layer: a
    // link card is fetched without a session, and the route resolves its
    // caller itself.
    let world_assets_router = thunderforge_server::assets_serve::world::router();
    let scene_assets_router =
        thunderforge_server::assets_serve::scene::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));
    // Spec 088 (US2): the base maps' pictures, for a signed-in caller.
    let base_maps_router =
        thunderforge_server::base_maps::routes::router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ));

    let graphql_router = Router::new()
        .route(
            "/graphql",
            get(graphql_playground)
                .post(graphql_handler)
                // Spec 002: uploadCanvasImage sends multipart-encoded
                // image bytes through this endpoint (GraphQL multipart
                // request spec) — axum's default 2MB body limit would
                // reject any real image well before storage/transcode's
                // own MAX_UPLOAD_BYTES check ever runs, mirroring the
                // same fix already applied to map_import's REST route.
                .route_layer(DefaultBodyLimit::max(
                    thunderforge_server::storage::transcode::MAX_UPLOAD_BYTES,
                )),
        )
        .route("/ws", get(graphql_ws_handler))
        // Spec 039 US7: GraphQL admits a disabled account and runs its own
        // allowlist, resolver by resolver — `authenticated_user` refuses one,
        // and exactly five surfaces use the `_even_if_disabled` form. Refusing
        // here instead would take the appeal and the download with it.
        .route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user_even_if_disabled,
        ));

    // Spec 015 (FR-002): deliberately NOT wrapped in
    // `require_authenticated_user` — see `graphql_public_handler`'s docs.
    let public_graphql_router = Router::new()
        .route("/graphql/public", post(graphql_public_handler))
        // Admits everybody; records only whether a session came with them.
        .route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::note_signed_in_caller,
        ));

    let api_router = Router::new()
        .route("/healthz", get(liveness_handler))
        .route("/readyz", get(readiness_handler))
        .route("/status", get(status_handler))
        .merge(graphql_router)
        .merge(public_graphql_router)
        .merge(thunderforge_server::auth::router())
        // Spec 123 US6: linking a Discord account. Each route reads the
        // session itself: the start needs one, and the callback refuses a
        // return that is not the person's who began it.
        .merge(thunderforge_server::discord::link::router())
        // Spec 041 FR-024, and the shape the whole admin surface should have.
        //
        // Every `/authentication/admin/` route lives in `auth::admin_router()`
        // and is refused here, by a layer, **before the handler is entered**.
        // Each handler also checks for itself, and that stays: two independent
        // mechanisms in front of "reset somebody else's second factor" is worth
        // the duplication. But the per-handler check is the fragile half — it
        // is correct today because each author remembered, and the next route
        // added would be admin-only in intent and open in fact. A layer is
        // guarded by construction.
        .merge(
            thunderforge_server::auth::admin_router().route_layer(from_fn_with_state(
                app_state.clone(),
                thunderforge_server::auth_middleware::require_admin_user,
            )),
        )
        .merge(user_router)
        .merge(user_export_router)
        .merge(world_router)
        .merge(map_import_router)
        .merge(canvas_assets_router)
        .merge(lore_assets_router)
        .merge(actor_assets_router)
        .merge(feedback_assets_router)
        .merge(sheet_file_router)
        .merge(scene_assets_router)
        .merge(world_assets_router)
        .merge(base_maps_router)
        // Spec 110/111: an upload ticket's URL. No signed-in layer: the
        // ticket in the path is the credential, and the route re-checks the
        // rights of the person it was issued to.
        .merge(thunderforge_server::image_upload_tickets::router())
        // Spec 112: the local AI suite's worker. No signed-in layer: the
        // worker key is the credential, and only these routes read one.
        .merge(thunderforge_server::image_generation::worker_routes::router())
        // Spec 117: a one-fetch link to a waiting picture. No signed-in
        // layer: the secret in the path is the credential.
        .merge(thunderforge_server::image_generation::candidate_link::router())
        // Spec 112: a generated picture, to the person who asked for it.
        .merge(
            thunderforge_server::image_generation::candidate::router().route_layer(
                from_fn_with_state(
                    app_state.clone(),
                    thunderforge_server::auth_middleware::require_authenticated_user,
                ),
            ),
        );
    // Spec 107: assistants through MCP.
    let api_router = mcp_mount::with_debug_mint(api_router, &app_state);
    let mcp = mcp_mount::assistants(&app_state, &schema, cli.port);

    let systems_admin_router =
        thunderforge_server::systems::admin_router().route_layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_admin_user,
        ));

    let app = Router::new()
        .nest(
            "/api",
            api_router
                .nest(
                    "/systems",
                    thunderforge_server::systems::router().merge(systems_admin_router),
                )
                .nest(
                    "/interface-packs",
                    thunderforge_server::interface_packs::router(),
                )
                // An unknown path under `/api` is a JSON 404, whatever the
                // client's fallback below does with every other path.
                .fallback(thunderforge_server::errors::handler_404),
        )
        // The uploads, the client's bundle, and the client itself for any
        // path that is none of the above. See `static_files`.
        // The demo comes first: `/demo` is a second client, and the first
        // one's fallback would otherwise answer for it.
        .merge(
            thunderforge_server::static_files::demo_router(&directories, &telemetry_status.browser)
                .layer(from_fn_with_state(
                    app_state.clone(),
                    thunderforge_server::static_files::require_demo_offered,
                )),
        )
        // Spec 086: the browser's runtime switch, before the clients' fallbacks.
        .merge(thunderforge_server::telemetry::served_config::router(
            &telemetry_status.browser,
        ))
        // Spec 105: a world page's card and noindex, before the client's
        // fallback answers for `/world/*` with the plain page.
        .merge(thunderforge_server::static_files::world_preview::router(
            &directories,
        ))
        .merge(thunderforge_server::static_files::router(&directories))
        .with_state(app_state.clone())
        .merge(mcp)
        .layer(from_fn(
            thunderforge_server::auth_middleware::rate_limit_auth_requests,
        ))
        .layer(from_fn_with_state(
            app_state.clone(),
            thunderforge_server::auth_middleware::require_csrf_for_session,
        ))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .layer(telemetry::http::layer())
        .layer(from_fn(telemetry::http::record_duration))
        // Compress responses. The engine wasm dominates first load and was
        // going out uncompressed: ~24.7MB release-built, ~4.15MB brotli. That
        // ratio is not incidental — wasm is highly repetitive, so it
        // compresses far better than typical binary content.
        //
        // Content negotiation means a client that asks for neither encoding
        // still gets identity, so this cannot break anything that was working;
        // it only takes the win where the browser already advertised support.
        //
        // Video and audio are skipped as images already are: they are
        // compressed in their own format, and a compressed answer cannot
        // be resumed in parts (spec 080 T021).
        .layer(
            CompressionLayer::new().br(true).gzip(true).compress_when(
                DefaultPredicate::new()
                    .and(NotForContentType::const_new("video/"))
                    .and(NotForContentType::const_new("audio/")),
            ),
        )
        .layer(CookieManagerLayer::new())
        .layer(Extension(schema));

    let addr = SocketAddr::new(cli.ip_address.parse().unwrap(), cli.port);
    tracing::debug!("listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap();

    // Spec 086: flush what is queued, off the async workers, since the
    // providers' shutdown waits on their export threads.
    if let Some(installed) = telemetry_guard {
        let _ = tokio::task::spawn_blocking(move || drop(installed)).await;
    }
}

async fn shutdown_signal() {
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

#[cfg(test)]
mod crucible_mode_tests {
    use super::*;

    #[test]
    fn defaults_to_local_when_unset() {
        assert!(matches!(
            resolve_crucible_mode(None, None),
            Ok(CrucibleModeChoice::Local)
        ));
    }

    #[test]
    fn explicit_local_resolves_to_local() {
        assert!(matches!(
            resolve_crucible_mode(Some("local"), None),
            Ok(CrucibleModeChoice::Local)
        ));
    }

    #[test]
    fn remote_with_a_valid_endpoint_resolves_to_remote() {
        let result = resolve_crucible_mode(Some("remote"), Some("http://127.0.0.1:8090"));
        assert!(matches!(result, Ok(CrucibleModeChoice::Remote(_))));
    }

    #[test]
    fn remote_with_no_endpoint_is_an_error() {
        assert!(resolve_crucible_mode(Some("remote"), None).is_err());
    }

    #[test]
    fn remote_with_a_malformed_endpoint_is_an_error() {
        assert!(resolve_crucible_mode(Some("remote"), Some("not a url")).is_err());
    }

    #[test]
    fn an_unrecognized_mode_is_an_error() {
        assert!(resolve_crucible_mode(Some("not-a-real-mode"), None).is_err());
    }
}
