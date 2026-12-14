//! Spec 107: AI assistants through MCP, wired into the app. Everything here
//! is the server crate's (`thunderforge_server::mcp`); this file only hands
//! it the app's schema and routers.

use axum::Router;
use axum::middleware::from_fn_with_state;
use thunderforge_server::state::AppState;

use crate::schema_roots::AppSchema;

/// The API router, with e2e's way to an assistant connection when this is
/// a debug build asked for it (T031); otherwise unchanged.
pub fn with_debug_mint(api_router: Router<AppState>, state: &AppState) -> Router<AppState> {
    match thunderforge_server::mcp::debug_mint::router() {
        Some(mint) => api_router.merge(mint.route_layer(from_fn_with_state(
            state.clone(),
            thunderforge_server::auth_middleware::require_authenticated_user,
        ))),
        None => api_router,
    }
}

/// `/mcp`, its tools read from this schema's `@mcp` fields (T033).
pub fn assistants(state: &AppState, schema: &AppSchema, port: u16) -> Router {
    let public_origin = std::env::var("THUNDERFORGE_PUBLIC_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
        .unwrap_or_else(|| format!("http://localhost:{port}"));
    let mounted = thunderforge_server::mcp::mount::mount(
        state.clone(),
        schema.clone(),
        &schema.sdl(),
        &public_origin,
    )
    .expect("the schema's @mcp fields make a valid set of tools");
    eprintln!(
        "[Server] 🤖 Assistants: {} tools at {}",
        mounted.tool_count,
        thunderforge_server::mcp::mount::PATH
    );
    mounted.router
}
