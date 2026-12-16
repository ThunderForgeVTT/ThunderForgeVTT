//! Shared domain models for ThunderForgeVTT
//!
//! These types are serializable and contain no database dependencies.
//! They serve as the canonical data shapes for:
//! - Server persistence (adapted to/from the server's row models)
//! - Engine state management (Bevy components)
//! - Frontend state (RxDB collections)
//!
//! All types must be serializable with serde to support GraphQL transport.

pub mod auth;
pub mod errors;
pub mod invites;
pub mod version;
pub mod world;

pub use auth::*;
pub use errors::*;
pub use invites::*;
pub use version::*;
pub use world::*;
