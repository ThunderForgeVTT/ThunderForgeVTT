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
