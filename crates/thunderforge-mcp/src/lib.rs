// TODO(shared): mcp-tools-from-graphql
//! MCP tools generated from a GraphQL schema.
//!
//! Proposed upstream as `mbr-mcp-graphql`; the proposal is
//! `~/development/mbround18-crates/specs/inbox/2026-12-14-mcp-tools-from-graphql.md`.
//! Keep this crate free of any one service's types so it can move there
//! unchanged.
//!
//! A service tags root fields with [`directive::mcp`]
//! (`@mcp(scope: String!, writes: String)`), prints its SDL, and hands it to
//! [`McpSurface::from_sdl`]. Each tagged query or mutation becomes a tool:
//! the field name, its description plus its scope, a JSON Schema of its
//! arguments, and a default selection. [`GraphQlToolServer`] serves those
//! tools over rmcp and leaves the rest to three traits: [`ToolExecutor`]
//! runs the operation, [`ToolFilter`] decides who sees what, and
//! [`InstructionsProvider`] writes each connection's `instructions`.

pub mod directive;
pub mod json_schema;
pub mod request;
pub mod selection;
pub mod server;
pub mod surface;

#[cfg(test)]
mod test_fixture;

pub use directive::{McpDirective, mcp};
pub use json_schema::{SchemaError, field_input_schema};
pub use request::{GraphQlRequest, RequestError, build_request};
pub use selection::{default_selection, default_selection_for};
pub use server::{
    AllTools, GraphQlToolServer, InstructionsProvider, ToolCall, ToolError, ToolExecutor,
    ToolFilter, render_within,
};
pub use surface::{
    McpSurface, OperationKind, SchemaIndex, SurfaceError, ToolArgument, ToolDescriptor,
};

/// The argument every tool takes on top of its field's: the response's
/// byte budget. Explained once in a server's instructions, never per tool.
pub const MAX_BYTES_ARGUMENT: &str = "max_bytes";

/// The budget of a call that sends no `max_bytes`.
pub const DEFAULT_MAX_BYTES: usize = 40_000;
