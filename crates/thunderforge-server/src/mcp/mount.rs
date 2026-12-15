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
use diesel::prelude::*;
use mbr_mcp_http::{HttpConfig, Layers, MountTable};
use rmcp::RoleServer;
use rmcp::service::RequestContext;
use serde_json::json;
use thunderforge_mcp::server::{GraphQlToolServer, InstructionsProvider, ToolFilter};
use thunderforge_mcp::{McpSurface, ToolDescriptor};
use tower::util::BoxCloneSyncServiceLayer;

use super::executor::ThunderForgeExecutor;
use super::grant::{McpGrant, Perspective, WorldCapabilities, world_capabilities};
use super::oauth::bearer::{Bearer, require_grant};
use super::scopes::SCOPES;
use crate::auth::world_membership::actor_in_world;
use crate::schema::{users, world_actors, worlds};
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
    let surface = Arc::new(McpSurface::from_sdl(sdl).map_err(|e| e.to_string())?);
    let tool_count = surface.tools().len();
    let origin = origin.trim_end_matches('/').to_owned();

    let server = GraphQlToolServer::new(
        surface,
        Arc::new(ThunderForgeExecutor::new(state.clone(), schema).with_origin(&origin)),
    )
    .with_filter(Arc::new(GrantedScopes))
    .with_instructions(Arc::new(Instructions {
        state: state.clone(),
    }))
    .with_implementation("thunderforge", env!("CARGO_PKG_VERSION"));

    let bearer = Bearer::new(state, origin.clone());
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

/// The tools an SDL makes, by name, sorted; or why it makes none.
pub fn tool_names(sdl: &str) -> Result<Vec<String>, String> {
    let surface = McpSurface::from_sdl(sdl).map_err(|e| e.to_string())?;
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

pub fn instructions_text(person: &str, client: &str, writes: bool, lines: &[WorldLine]) -> String {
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
         page's nextCursor. Results over max_bytes are cut with a footer saying so.\n\
         You cannot delete anything, and you cannot run the table: no turns, rolls,\n\
         tokens, combat, scenes in play, objective progress or rewards.",
    );
    text
}

#[async_trait]
impl InstructionsProvider for Instructions {
    async fn instructions(&self, ctx: &RequestContext<RoleServer>) -> Option<String> {
        let grant = grant_of(ctx)?;
        let mut conn = self.state.db_pool.get().ok()?;
        tokio::task::spawn_blocking(move || -> QueryResult<String> {
            let person: String = users::table
                .find(grant.user_id)
                .select(users::username)
                .first(&mut conn)?;
            let mut lines = Vec::new();
            for world in &grant.worlds {
                let name: String = worlds::table
                    .find(world.world_id)
                    .select(worlds::name)
                    .first(&mut conn)?;
                let character = match world.actor_id {
                    Some(actor) => world_actors::table
                        .find(actor)
                        .select(world_actors::label)
                        .first::<String>(&mut conn)
                        .optional()?
                        .map(|label| (label, actor)),
                    None => None,
                };
                lines.push(WorldLine {
                    name,
                    id: world.world_id,
                    perspective: world.perspective,
                    character,
                    runs_world: actor_in_world(&mut conn, grant.user_id, false, world.world_id)
                        .role
                        .is_some_and(|r| r.runs_the_world()),
                    capabilities: world_capabilities(&mut conn, world.world_id)?,
                });
            }
            let writes = grant.scopes.iter().any(|s| super::scopes::is_write(s));
            Ok(instructions_text(
                &person,
                &grant.client_name,
                writes,
                &lines,
            ))
        })
        .await
        .ok()?
        .ok()
    }
}

#[cfg(test)]
#[path = "mount_tests.rs"]
mod tests;
