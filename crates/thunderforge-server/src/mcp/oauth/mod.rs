//! The OAuth side of assistant connections (spec 107, contracts/oauth.md).
//!
//! TODO(shared): mcp-oauth-authorization-server
//! (`~/development/mbround18-crates/specs/inbox/2026-12-14-mcp-oauth-authorization-server.md`).
//! A stopgap until the shared crates offer an authorization server: this
//! instance is both the authorization server and the protected resource.

pub mod bearer;
pub mod client_metadata;
pub mod http;
pub mod store;
pub(crate) mod store_pg;
pub mod tokens;
