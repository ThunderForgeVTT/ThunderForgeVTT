//! The `@mcp(scope: String!, writes: String)` field directive.
//!
//! Declared once here and re-exported for the service that applies it:
//!
//! ```ignore
//! use thunderforge_mcp::directive::mcp;
//!
//! #[graphql(directive = mcp::apply("world:read".to_string(), None))]
//! async fn world_lore_entries(&self, world_id: UUID) -> Vec<LoreEntry> { .. }
//! ```
//!
//! async-graphql prints each invocation into `Schema::sdl()`, which is where
//! [`crate::surface::McpSurface::from_sdl`] reads it back (research R1).

use async_graphql::parser::types::ConstDirective;
use async_graphql::{Positioned, Value as ConstValue};

/// The directive's name as it appears in SDL, without the `@`.
pub const DIRECTIVE_NAME: &str = "mcp";

/// Marks a root query or mutation field as an MCP tool. `scope` is the
/// permission a caller needs to see it; `writes` names, for a mutation, the
/// kind of thing it writes (free text to this crate).
#[allow(non_camel_case_types, unused_variables)]
#[async_graphql::TypeDirective(location = "FieldDefinition")]
pub fn mcp(scope: String, writes: Option<String>) {}

/// The `@mcpBody` field directive (spec 117): marks a field holding a whole
/// body (an entry's text, its rendered HTML). A tool's default selection
/// takes it only on the type a read returns ([`crate::selection`]).
///
/// ```ignore
/// #[graphql(directive = thunderforge_mcp::directive::mcp_body::apply())]
/// async fn content(&self) -> String { .. }
/// ```
#[allow(non_camel_case_types)]
#[async_graphql::TypeDirective(name = "mcpBody", location = "FieldDefinition")]
pub fn mcp_body() {}

/// The `@mcpBody` directive's name as it appears in SDL.
pub const BODY_DIRECTIVE_NAME: &str = "mcpBody";

/// Whether `field` is marked `@mcpBody`.
#[must_use]
pub fn is_body(field: &async_graphql::parser::types::FieldDefinition) -> bool {
    field
        .directives
        .iter()
        .any(|d| d.node.name.node.as_str() == BODY_DIRECTIVE_NAME)
}

/// The `@mcpExpand` field directive (spec 119 pilot follow-up): marks an
/// object field worth selecting even two levels down. One level down, a
/// tool's default selection takes only leaves ([`crate::selection`]); a field
/// carrying this directive is selected there too, with its own leaves, and
/// no further. Opt-in, so no other tool's selection changes.
///
/// ```ignore
/// #[graphql(directive = thunderforge_mcp::directive::mcp_expand::apply())]
/// pub link: SheetContentLink,
/// ```
#[allow(non_camel_case_types)]
#[async_graphql::TypeDirective(name = "mcpExpand", location = "FieldDefinition")]
pub fn mcp_expand() {}

/// The `@mcpExpand` directive's name as it appears in SDL.
pub const EXPAND_DIRECTIVE_NAME: &str = "mcpExpand";

/// Whether `field` is marked `@mcpExpand`.
#[must_use]
pub fn is_expanded(field: &async_graphql::parser::types::FieldDefinition) -> bool {
    field
        .directives
        .iter()
        .any(|d| d.node.name.node.as_str() == EXPAND_DIRECTIVE_NAME)
}

/// One `@mcp` invocation read from SDL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpDirective {
    pub scope: String,
    pub writes: Option<String>,
}

/// Reads the `@mcp` invocation among `directives`, if there is one.
///
/// # Errors
///
/// A plain sentence when the directive is there but malformed: no `scope`,
/// an empty one, a non-string argument, an unknown argument, or two `@mcp`
/// on one field.
pub fn read_mcp_directive(
    directives: &[Positioned<ConstDirective>],
) -> Result<Option<McpDirective>, String> {
    let mut found = directives
        .iter()
        .filter(|d| d.node.name.node.as_str() == DIRECTIVE_NAME);
    let Some(directive) = found.next() else {
        return Ok(None);
    };
    if found.next().is_some() {
        return Err("@mcp appears more than once".into());
    }
    let mut scope = None;
    let mut writes = None;
    for (name, value) in &directive.node.arguments {
        let text = match &value.node {
            ConstValue::String(s) => Some(s.clone()),
            ConstValue::Null => None,
            other => return Err(format!("@mcp({}) must be a string, not {other}", name.node)),
        };
        match name.node.as_str() {
            "scope" => scope = text,
            "writes" => writes = text,
            other => return Err(format!("@mcp has no argument `{other}`")),
        }
    }
    match scope {
        Some(scope) if !scope.trim().is_empty() => Ok(Some(McpDirective { scope, writes })),
        _ => Err("@mcp needs a non-empty `scope`".into()),
    }
}
