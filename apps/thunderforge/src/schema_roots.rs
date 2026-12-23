//! The GraphQL schema, core plus whatever the packs contribute.
//!
//! # Why this is in the binary
//!
//! `async-graphql` composes a schema from types named at compile time, so
//! *something* has to name a pack's query and mutation types. That looked
//! like the registry FR-029 forbids, and it is not: a `MergedObject` entry
//! carries no information that can drift. It says a type exists and should be
//! merged, and nothing about that system's data shapes, validators or rules.
//! If the pack changes its mutations the entry does not; if the type goes
//! away the build fails loudly rather than drifting quietly.
//!
//! That is the same argument that exempts `system_packs.rs`'s
//! `use <pack> as _;` lines, and it is why both live here, in the crate whose
//! whole job is composition. The distinction worth holding is between shared
//! code *deciding* something per system at runtime — which is the violation —
//! and shared code *composing* at build time, which is a dependency.
//!
//! See `specs/032-pack-architecture/research.md` § F-5 and ADR-063.

use async_graphql::MergedObject;

/// Everything queryable: the product's own roots, then each pack's.
#[derive(MergedObject, Default)]
pub struct AppQueryRoot(
    thunderforge_server::graphql::QueryRoot,
    thunderforge_system_genie::GenieSessionQuery,
    thunderforge_system_roll_for_shoes::RollForShoesSettingsQuery,
    thunderforge_system_roll_for_shoes::RollForShoesTableQuery,
    // Spec 127 T018: `_probePanic`, in a `panic-probe` build only.
    #[cfg(feature = "panic-probe")] thunderforge_server::resilience::probe::ProbeQuery,
);

/// Everything mutable, same shape.
#[derive(MergedObject, Default)]
pub struct AppMutationRoot(
    thunderforge_server::graphql::MutationRoot,
    thunderforge_system_genie::GenieSessionMutation,
    thunderforge_system_roll_for_shoes::RollForShoesRollMutation,
    thunderforge_system_roll_for_shoes::RollForShoesSettingsMutation,
    thunderforge_system_roll_for_shoes::RollForShoesTableMutation,
);

/// Every subscription. The server's own; in a `panic-probe` build (spec 127
/// T018, never shipped) also `probePanic` and `probeTicks`.
#[cfg(not(feature = "panic-probe"))]
pub type AppSubscriptionRoot = thunderforge_server::graphql::SubscriptionRoot;

#[cfg(feature = "panic-probe")]
#[derive(async_graphql::MergedSubscription, Default)]
pub struct AppSubscriptionRoot(
    thunderforge_server::graphql::SubscriptionRoot,
    thunderforge_server::resilience::probe::ProbeSubscription,
);

pub type AppSchema = async_graphql::Schema<AppQueryRoot, AppMutationRoot, AppSubscriptionRoot>;
