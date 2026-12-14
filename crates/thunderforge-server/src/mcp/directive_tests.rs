use async_graphql::{EmptyMutation, EmptySubscription, Schema};
use thunderforge_mcp::McpSurface;

use crate::graphql::queries::lore::LoreQuery;

fn sdl() -> String {
    Schema::build(LoreQuery, EmptyMutation, EmptySubscription)
        .finish()
        .sdl()
}

#[test]
fn the_schema_prints_the_directive_on_the_tagged_field() {
    let sdl = sdl();
    let line = sdl
        .lines()
        .find(|line| line.contains("worldLoreEntries("))
        .expect("worldLoreEntries is in the schema");
    assert!(line.contains("@mcp(scope: \"world:read\")"), "{line}");
}

#[test]
fn the_surface_reads_it_back_as_a_tool() {
    let surface = McpSurface::from_sdl(&sdl()).expect("the SDL parses");
    let tool = surface
        .tool("worldLoreEntries")
        .expect("worldLoreEntries is a tool");
    assert_eq!(tool.scope, "world:read");
    assert!(tool.writes.is_none());
}
