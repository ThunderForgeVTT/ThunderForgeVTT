//! `/mcp`, built from the schema the server already serves (spec 107,
//! contracts/mcp.md, T033).
//!
//! The app hands over its merged schema; the tools are read from its SDL at
//! startup, so a field tagged `@mcp` is a tool with nothing else to write.
//! In front of it: the bearer door (switch, then token), the host check
//! (the public host, plus loopback in a debug build) and the 1 MiB body
//! limit. The protected-resource metadata sits outside the door.

use std::sync::Arc;

use async_trait::async_trait;
use axum::Json;
use axum::middleware::from_fn_with_state;
use axum::routing::get;
use mbr_mcp_http::{HttpConfig, Layers, MountTable};
use rmcp::RoleServer;
use rmcp::service::RequestContext;
use serde_json::json;
use thunderforge_mcp::server::{GraphQlToolServer, InstructionsProvider, ToolFilter};
use thunderforge_mcp::{McpSurface, ToolDescriptor};
use tower::util::BoxCloneSyncServiceLayer;

use super::executor::ThunderForgeExecutor;
use super::grant::{McpGrant, Perspective, WorldCapabilities, world_capabilities_pg};
use super::oauth::bearer::{Bearer, require_grant};
use super::scopes::{CONTENT_DELETE, SCOPES};
use crate::auth::world_membership::actor_in_world_pg;
use crate::state::AppState;

pub const PATH: &str = "/mcp";

/// What the app needs back: the router to merge, and how many tools it has.
pub struct Mounted {
    pub router: axum::Router,
    pub tool_count: usize,
}

/// Builds `/mcp` over `schema`, whose SDL is `sdl`. `origin` is the
/// instance's public origin (`THUNDERFORGE_PUBLIC_URL`).
pub fn mount<E>(state: AppState, schema: E, sdl: &str, origin: &str) -> Result<Mounted, String>
where
    E: async_graphql::Executor + Send + Sync + 'static,
{
    mount_inner(state, schema, sdl, origin, None)
}

/// Tests only: [`mount`] as if the instance switch were `on`, at the door
/// and in the executor alike.
#[cfg(any(test, feature = "test-support"))]
pub fn mount_with_switch<E>(
    state: AppState,
    schema: E,
    sdl: &str,
    origin: &str,
    on: bool,
) -> Result<Mounted, String>
where
    E: async_graphql::Executor + Send + Sync + 'static,
{
    mount_inner(state, schema, sdl, origin, Some(on))
}

fn mount_inner<E>(
    state: AppState,
    schema: E,
    sdl: &str,
    origin: &str,
    switch: Option<bool>,
) -> Result<Mounted, String>
where
    E: async_graphql::Executor + Send + Sync + 'static,
{
    let surface = Arc::new(surface_from_sdl(sdl)?);
    let tool_count = surface.tools().len();
    let origin = origin.trim_end_matches('/').to_owned();

    let executor = ThunderForgeExecutor::new(state.clone(), schema).with_origin(&origin);
    #[cfg(any(test, feature = "test-support"))]
    let executor = match switch {
        Some(on) => executor.with_switch(on),
        None => executor,
    };
    let server = GraphQlToolServer::new(surface, Arc::new(executor))
        .with_filter(Arc::new(GrantedScopes))
        .with_instructions(Arc::new(Instructions {
            state: state.clone(),
        }))
        .with_implementation("thunderforge", env!("CARGO_PKG_VERSION"));

    let bearer = match switch {
        #[cfg(any(test, feature = "test-support"))]
        Some(on) => Bearer::with_switch(state, origin.clone(), on),
        _ => Bearer::new(state, origin.clone()),
    };
    let metadata_origin = origin.clone();
    let layers = Layers {
        auth: Some(BoxCloneSyncServiceLayer::new(from_fn_with_state(
            bearer,
            require_grant,
        ))),
        metadata: Some(get(move || {
            let origin = metadata_origin.clone();
            async move { Json(protected_resource_metadata(&origin)) }
        })),
        ..Layers::default()
    };

    let router = MountTable::new(HttpConfig::default().allowed_hosts(allowed_hosts(&origin)))
        .add(PATH, move || server.clone())
        .map_err(|e| e.to_string())?
        .layers(layers)
        .into_router()
        .map_err(|e| e.to_string())?;
    Ok(Mounted { router, tool_count })
}

/// The tools an SDL makes, each removal and discard marked destructive.
pub fn surface_from_sdl(sdl: &str) -> Result<McpSurface, String> {
    let mut surface = McpSurface::from_sdl(sdl).map_err(|e| e.to_string())?;
    surface.mark_destructive(is_destructive);
    Ok(surface)
}

/// Spec 121 (G1): writes outside `content:delete` that throw away what the
/// person cannot get back. With every `content:delete` tool, they are the
/// tools hinted destructive (`mcp::mount::is_destructive`), so a client asks
/// the person first. An edit that keeps revisions is not listed, nor is a
/// step that can simply be run again for the same result.
pub const DISCARDING: &[(&str, &str)] = &[
    (
        "discardGeneratedImage",
        "Throws a finished picture away; it cannot be made again the same.",
    ),
    (
        "cancelImageGeneration",
        "Stops a picture in the making; what was made so far is lost.",
    ),
    (
        "clearRulesMark",
        "Deletes the mark with the Game Master's note on it, which is kept nowhere else.",
    ),
];
/// Spec 121 (G1): a tool a client should ask the person about first. Every
/// removal sits under `content:delete` (the surface tables hold the tags
/// to that); the few other writes that throw something away are listed in
/// `DISCARDING`.
pub fn is_destructive(tool: &ToolDescriptor) -> bool {
    tool.scope == CONTENT_DELETE || DISCARDING.iter().any(|(name, _)| *name == tool.name)
}

/// The tools an SDL makes, by name, sorted; or why it makes none.
pub fn tool_names(sdl: &str) -> Result<Vec<String>, String> {
    let surface = surface_from_sdl(sdl)?;
    let mut names: Vec<String> = surface.tools().iter().map(|t| t.name.clone()).collect();
    names.sort();
    Ok(names)
}

/// The public host (with and without its port) and, in a debug build,
/// loopback.
pub fn allowed_hosts(origin: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    if let Ok(url) = url::Url::parse(origin)
        && let Some(host) = url.host_str()
    {
        hosts.push(host.to_owned());
        if let Some(port) = url.port_or_known_default() {
            hosts.push(format!("{host}:{port}"));
        }
    }
    if cfg!(debug_assertions) || hosts.is_empty() {
        hosts.extend(["localhost", "127.0.0.1", "::1"].map(str::to_owned));
    }
    hosts
}

pub fn protected_resource_metadata(origin: &str) -> serde_json::Value {
    json!({
        "resource": format!("{origin}{PATH}"),
        "authorization_servers": [origin],
        "scopes_supported": SCOPES.iter().map(|(scope, _)| *scope).collect::<Vec<_>>(),
        "bearer_methods_supported": ["header"],
    })
}

fn grant_of(ctx: &RequestContext<RoleServer>) -> Option<McpGrant> {
    ctx.extensions
        .get::<axum::http::request::Parts>()?
        .extensions
        .get::<McpGrant>()
        .cloned()
}

/// A connection lists only the tools its scopes allow (FR-017).
struct GrantedScopes;

#[async_trait]
impl ToolFilter for GrantedScopes {
    async fn visible(&self, ctx: &RequestContext<RoleServer>, tool: &ToolDescriptor) -> bool {
        grant_of(ctx).is_some_and(|grant| grant.scopes.contains(&tool.scope))
    }
}

/// The `instructions` a connection is greeted with (contracts/mcp.md).
struct Instructions {
    state: AppState,
}

/// One world, as the instructions describe it.
pub struct WorldLine {
    pub name: String,
    pub id: uuid::Uuid,
    pub perspective: Perspective,
    pub character: Option<(String, uuid::Uuid)>,
    pub runs_world: bool,
    pub capabilities: WorldCapabilities,
}

pub fn instructions_text(
    person: &str,
    client: &str,
    scopes: &std::collections::BTreeSet<String>,
    lines: &[WorldLine],
) -> String {
    let writes = scopes.iter().any(|s| super::scopes::is_write(s));
    let mut text = format!("ThunderForge, for {person}, via {client}.\nWorlds you may use:\n");
    for line in lines {
        let mut entry = format!("- {} (id {}): ", line.name, line.id);
        match (&line.perspective, &line.character) {
            (Perspective::Character, Some((name, id))) => {
                entry.push_str(&format!("as {name} (character id {id})"));
            }
            _ => entry.push_str("as Game Master"),
        }
        let may_write = match line.perspective {
            Perspective::GameMaster => true,
            Perspective::Character if line.runs_world => line.capabilities.gm_character_write,
            Perspective::Character => line.capabilities.players_write,
        };
        if writes && !may_write {
            entry.push_str(
                ", reading only:\n  its Game Master has not allowed assistants to write there",
            );
        }
        text.push_str(&entry);
        text.push('\n');
    }
    text.push_str(
        "Pass these ids as worldId. Lists are paged: pass `after` from the last\n\
         page's nextCursor. Results over max_bytes are cut with a footer saying so.\n",
    );
    // Spec 121 (G2): what may be removed follows from what was granted.
    if scopes.contains(CONTENT_DELETE) {
        text.push_str(
            "You may remove lore, items, abilities, objectives, inventory entries and\n\
             images you may delete; ask the person before you do.\n\
             You cannot run the table: no turns, rolls, tokens, combat, scenes in play,\n\
             objective progress or rewards.",
        );
    } else {
        text.push_str(
            "You cannot delete anything, and you cannot run the table: no turns, rolls,\n\
             tokens, combat, scenes in play, objective progress or rewards.",
        );
    }
    text
}

#[async_trait]
impl InstructionsProvider for Instructions {
    async fn instructions(&self, ctx: &RequestContext<RoleServer>) -> Option<String> {
        let grant = grant_of(ctx)?;
        let mut conn = crate::db::acquire(&self.state.pg).await.ok()?;
        let conn = &mut *conn;
        let person = sqlx::query_scalar!("SELECT username FROM users WHERE id = $1", grant.user_id)
            .fetch_one(&mut *conn)
            .await
            .ok()?;
        let mut lines = Vec::new();
        for world in &grant.worlds {
            let name = sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world.world_id)
                .fetch_one(&mut *conn)
                .await
                .ok()?;
            let character = match world.actor_id {
                Some(actor) => {
                    sqlx::query_scalar!("SELECT label FROM world_actors WHERE id = $1", actor)
                        .fetch_optional(&mut *conn)
                        .await
                        .ok()?
                        .map(|label| (label, actor))
                }
                None => None,
            };
            lines.push(WorldLine {
                name,
                id: world.world_id,
                perspective: world.perspective,
                character,
                runs_world: actor_in_world_pg(conn, grant.user_id, false, world.world_id)
                    .await
                    .role
                    .is_some_and(|r| r.runs_the_world()),
                capabilities: world_capabilities_pg(conn, world.world_id).await.ok()?,
            });
        }
        Some(instructions_text(
            &person,
            &grant.client_name,
            &grant.scopes,
            &lines,
        ))
    }
}

#[cfg(test)]
#[path = "mount_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mount_http_tests.rs"]
mod http_tests;
