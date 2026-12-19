//! The `@mcp` directive, declared once in `thunderforge-mcp` and applied here
//! on the resolvers an assistant may call (spec 107, research R1):
//!
//! ```ignore
//! #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
//! ```
//!
//! The scope must be one of [`super::scopes::SCOPES`]; the surface test
//! fails the build otherwise.

pub use thunderforge_mcp::directive::{mcp, mcp_body, mcp_expand};

#[cfg(test)]
#[path = "directive_tests.rs"]
mod tests;
