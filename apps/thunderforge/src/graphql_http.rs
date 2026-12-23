//! The GraphQL endpoints' handlers: the signed-in and anonymous HTTP
//! endpoints, the socket upgrade and the playground. Split out of `main.rs`.

use async_graphql::http::{ALL_WEBSOCKET_PROTOCOLS, GraphQLPlaygroundConfig, playground_source};
use async_graphql_axum::{GraphQLProtocol, GraphQLResponse};
use axum::{
    Extension,
    extract::WebSocketUpgrade,
    response::{Html, IntoResponse, Response},
};

use crate::schema_roots::AppSchema;

pub async fn graphql_playground() -> impl IntoResponse {
    Html(playground_source(
        GraphQLPlaygroundConfig::new("/api/graphql").subscription_endpoint("/api/ws"),
    ))
}

pub async fn graphql_handler(
    Extension(schema): Extension<AppSchema>,
    Extension(auth_user): Extension<thunderforge_server::auth_middleware::AuthenticatedUser>,
    headers: axum::http::HeaderMap,
    request: axum::extract::Request,
) -> Response {
    // Spec 127 US3: read under the body caps (1 MiB JSON, 50 MiB multipart).
    let req = match thunderforge_server::resilience::graphql_single(request).await {
        Ok(req) => req,
        Err(refused) => return refused,
    };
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
    let req = req
        .data(auth_user)
        .data(last_event)
        .data(view_as)
        .data(thunderforge_server::resilience::budgets::Budget::signed_in());
    GraphQLResponse::from(schema.execute(req).await).into_response()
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
pub async fn graphql_public_handler(
    Extension(schema): Extension<AppSchema>,
    Extension(signed_in): Extension<thunderforge_server::graphql::anonymous::SignedInCaller>,
    headers: axum::http::HeaderMap,
    request: axum::extract::Request,
) -> Response {
    // Spec 127 US3: the anonymous endpoint reads under the same caps.
    let req = match thunderforge_server::resilience::graphql_single(request).await {
        Ok(req) => req,
        Err(refused) => return refused,
    };
    // Spec 026 (FR-009c) and ADR-071: the four anonymous share reads are rate
    // limited, and this is the only layer that can see who the caller is — the
    // resolver has headers nowhere. Derived with the same `client_ip` the auth
    // limiter uses, so the two cannot disagree about who somebody is.
    let caller = thunderforge_server::graphql::anonymous::AnonymousCaller(
        thunderforge_server::auth_middleware::client_ip(&headers),
    );
    // Spec 127 US3: the anonymous budgets.
    let req = req
        .data(caller)
        .data(signed_in)
        .data(thunderforge_server::resilience::budgets::Budget::anonymous());
    GraphQLResponse::from(schema.execute(req).await).into_response()
}

pub async fn graphql_ws_handler(
    Extension(schema): Extension<AppSchema>, // Changed from State to Extension
    Extension(auth_user): Extension<thunderforge_server::auth_middleware::AuthenticatedUser>,
    protocol: GraphQLProtocol,
    ws: WebSocketUpgrade,
) -> Response {
    // Spec 127 US3: a message over 1 MiB closes that socket with 1009.
    thunderforge_server::graphql::websocket::capped(ws)
        .protocols(ALL_WEBSOCKET_PROTOCOLS)
        .on_upgrade(move |socket| {
            // Counting, the caller and the idle timeout live in the server
            // crate, where they are tested; see `graphql::websocket`.
            thunderforge_server::graphql::websocket::serve_upgraded(
                socket, schema, protocol, auth_user,
            )
        })
}
