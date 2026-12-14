//! T015: the surface is exactly the tagged root fields.

use super::*;
use crate::test_fixture::{FIXTURE_SDL, fixture_with};

fn surface() -> McpSurface {
    McpSurface::from_sdl(FIXTURE_SDL).expect("fixture parses")
}

#[test]
fn only_tagged_fields_become_tools() {
    let surface = surface();
    let names: Vec<&str> = surface.tools().iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "worldLoreEntries",
            "loreEntry",
            "recentEntries",
            "worldCount",
            "createLoreEntry"
        ]
    );
}

#[test]
fn tools_carry_description_scope_and_writes() {
    let surface = surface();
    let read = surface.tool("worldLoreEntries").expect("tagged");
    assert_eq!(
        read.description.as_deref(),
        Some("Lore entries in a world, newest first.")
    );
    assert_eq!(read.scope, "world:read");
    assert_eq!(read.writes, None);
    assert_eq!(read.operation, OperationKind::Query);
    assert_eq!(read.return_type, "LoreEntryPage!");

    let write = surface.tool("createLoreEntry").expect("tagged");
    assert_eq!(write.description.as_deref(), Some("Creates a lore entry."));
    assert_eq!(write.scope, "lore:write");
    assert_eq!(write.writes.as_deref(), Some("lore_entry"));
    assert_eq!(write.operation, OperationKind::Mutation);

    let bare = surface.tool("loreEntry").expect("tagged");
    assert_eq!(bare.description, None);
}

#[test]
fn untagged_fields_are_not_tools() {
    let surface = surface();
    for name in ["secretThing", "setFlag", "uploadMap", "worldEvents"] {
        assert!(surface.tool(name).is_none(), "{name} must not be a tool");
    }
}

#[test]
fn the_tool_description_names_its_scope() {
    let surface = surface();
    assert_eq!(
        surface.tool("worldLoreEntries").unwrap().mcp_description(),
        "Lore entries in a world, newest first.\n\nScope: world:read."
    );
    assert_eq!(
        surface.tool("loreEntry").unwrap().mcp_description(),
        "Scope: world:read."
    );
}

#[test]
fn arguments_are_listed_with_their_types() {
    let surface = surface();
    let tool = surface.tool("worldLoreEntries").unwrap();
    let args: Vec<(&str, &str, &str, bool)> = tool
        .arguments
        .iter()
        .map(|a| {
            (
                a.name.as_str(),
                a.graphql_type.as_str(),
                a.base_type.as_str(),
                a.required,
            )
        })
        .collect();
    assert_eq!(
        args,
        [
            ("worldId", "UUID!", "UUID", true),
            ("after", "String", "String", false),
            ("first", "Int", "Int", false),
            ("includeArchived", "Boolean", "Boolean", false),
        ]
    );
}

#[test]
fn a_duplicate_name_across_roots_is_an_error() {
    let sdl = r#"
        type Query { same: Int @mcp(scope: "a") }
        type Mutation { same: Int @mcp(scope: "b") }
    "#;
    match McpSurface::from_sdl(sdl) {
        Err(SurfaceError::DuplicateTool { name }) => assert_eq!(name, "same"),
        other => panic!("expected a duplicate-tool error, got {other:?}"),
    }
}

#[test]
fn default_root_names_are_found_without_a_schema_block() {
    let sdl = r#"
        type Query { a: Int @mcp(scope: "s") }
        type Mutation { b: Int @mcp(scope: "s", writes: "thing") }
    "#;
    let surface = McpSurface::from_sdl(sdl).unwrap();
    assert_eq!(surface.tool("a").unwrap().operation, OperationKind::Query);
    assert_eq!(
        surface.tool("b").unwrap().operation,
        OperationKind::Mutation
    );
}

#[test]
fn a_tagged_subscription_is_an_error() {
    let sdl = r#"
        type Query { a: Int }
        type Subscription { ticks: Int @mcp(scope: "s") }
    "#;
    assert!(matches!(
        McpSurface::from_sdl(sdl),
        Err(SurfaceError::TaggedSubscription { .. })
    ));
}

#[test]
fn a_tag_off_the_roots_is_an_error() {
    let sdl = r#"
        type Query { a: Thing }
        type Thing { b: Int @mcp(scope: "s") }
    "#;
    assert!(matches!(
        McpSurface::from_sdl(sdl),
        Err(SurfaceError::TaggedNonRoot { .. })
    ));
}

#[test]
fn a_tag_without_a_scope_is_an_error() {
    let sdl = r#"type Query { a: Int @mcp(writes: "x") }"#;
    assert!(matches!(
        McpSurface::from_sdl(sdl),
        Err(SurfaceError::Directive { .. })
    ));
}

#[test]
fn a_tagged_field_with_an_upload_argument_is_unexposable() {
    let sdl = fixture_with(
        "",
        r#"  importMap(worldId: UUID!, file: Upload!): Boolean! @mcp(scope: "map:write")"#,
    );
    match McpSurface::from_sdl(&sdl) {
        Err(SurfaceError::Unexposable { field, reason }) => {
            assert_eq!(field, "importMap");
            assert!(reason.contains("Upload"), "{reason}");
        }
        other => panic!("expected unexposable, got {other:?}"),
    }
}

#[test]
fn an_argument_named_max_bytes_is_unexposable() {
    let sdl = fixture_with(r#"  sized(max_bytes: Int): Int @mcp(scope: "s")"#, "");
    assert!(matches!(
        McpSurface::from_sdl(&sdl),
        Err(SurfaceError::Unexposable { .. })
    ));
}

#[test]
fn malformed_sdl_is_a_parse_error() {
    assert!(matches!(
        McpSurface::from_sdl("type Query {"),
        Err(SurfaceError::Parse(_))
    ));
}

#[test]
fn tools_are_precomputed_with_schema_and_selection() {
    let surface = surface();
    let tool = surface.tool("worldLoreEntries").unwrap();
    assert_eq!(tool.input_schema["type"], "object");
    assert_eq!(
        tool.selection.as_deref(),
        Some("{ nodes { id title kind tags } nextCursor }")
    );
    assert_eq!(surface.tool("worldCount").unwrap().selection, None);
}

/// R1: async-graphql prints the directive into `Schema::sdl()`, and the
/// surface reads it back from there.
mod from_async_graphql {
    use crate::directive::mcp;
    use crate::surface::{McpSurface, OperationKind};
    use async_graphql::{EmptySubscription, Object, Schema};

    struct Query;

    #[Object]
    impl Query {
        /// Says hello.
        #[graphql(directive = mcp::apply("world:read".to_string(), None))]
        async fn hello(&self, name: String) -> String {
            name
        }

        async fn hidden(&self) -> i32 {
            1
        }
    }

    struct Mutation;

    #[Object]
    impl Mutation {
        #[graphql(directive = mcp::apply("lore:write".to_string(), Some("lore_entry".to_string())))]
        async fn write_lore(&self, title: String) -> String {
            title
        }
    }

    #[test]
    fn the_printed_sdl_yields_the_tagged_fields() {
        let schema = Schema::build(Query, Mutation, EmptySubscription).finish();
        let surface = McpSurface::from_sdl(&schema.sdl()).expect("sdl parses");
        let names: Vec<&str> = surface.tools().iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["hello", "writeLore"]);

        let hello = surface.tool("hello").unwrap();
        assert_eq!(hello.description.as_deref(), Some("Says hello."));
        assert_eq!(hello.scope, "world:read");
        assert_eq!(hello.writes, None);

        let write = surface.tool("writeLore").unwrap();
        assert_eq!(write.operation, OperationKind::Mutation);
        assert_eq!(write.writes.as_deref(), Some("lore_entry"));
    }
}
