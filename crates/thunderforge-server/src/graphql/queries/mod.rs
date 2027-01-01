//! GraphQL query modules organized by domain.
//!
//! Each module contains a Query struct that implements a set of related queries.
//! The main graphql.rs merges all queries into the QueryRoot for the GraphQL schema.

pub mod ability;
pub mod ability_vocabulary;
// Spec 046: attacks and offers, read per viewer.
pub mod attacks;
// Spec 031: `authoringTools(worldId)` — which tools the caller may use.
pub mod actor;
// Spec 132: `actorsGallery(worldId)`.
pub mod actors_gallery;
// Spec 132: `actorsOfLoreEntry(loreEntryId)`.
pub mod actors_of_lore_entry;
pub mod admin;
pub mod authoring_tools;
/// Spec 049 / 050: `myLibrary`, `compendium`, `compendiumEntries` — one
/// account's shelf. Account-scoped throughout; there is no world-scoped read.
pub mod compendium;
pub mod healthcheck;
pub mod interactives;
pub mod inventory;
pub mod invite;
pub mod item;
/// Spec 039: `sharingTerms`, `operatorStatement`, `legalDocumentVersion` — the
/// words a client must show before it can publish, and the archive an old
/// agreement resolves through.
pub mod legal;
pub mod levels;
pub mod lore;
// Spec 034: `loreRepositoryConnection`, `loreSyncRuns`,
// `instanceRepositoryIntegration`.
pub mod lore_sync;
pub mod moderation;
// Spec 051: `playPauseCandidates`, `playPauses` (operators) and
// `worldPlayState` (members), kept apart by what each selects.
pub mod play_pause;
pub mod roll;
#[cfg(test)]
mod roll_feed_tests;
#[cfg(test)]
mod roll_offers_tests;
pub mod scene;
// Spec 082: `shapeCreators(sceneId)` — who drew on a scene, for the GM.
pub mod shape_creators;
// Spec 048: `sheetImportPreview` and `actorImports`.
pub mod sheet_import;
// Spec 039 US5: `myStanding`, `accountStanding`, `myNotices`.
pub mod standing;
pub mod token_attributes;
pub mod token_grid;
pub mod token_status;
pub mod token_vision;
pub mod user;
// The reconnect catch-up (`worldEventsSince`) — what a client missed while
// its socket was down, read from the durable record rather than the wire.
pub mod world_content;
pub mod world_events_since;
// Spec 028: the client-cache delta-sync plan (`worldSyncPlan`).
pub mod world_sync_plan;
// A world by its figures, counted server-side for the dashboard.
pub mod world_statistics;

pub use ability::AbilityQuery;
pub use ability_vocabulary::AbilityVocabularyQuery;
pub use actor::ActorQuery;
pub use actors_gallery::ActorsGalleryQuery;
pub use actors_of_lore_entry::ActorsOfLoreEntryQuery;
pub use admin::AdminQuery;
pub use authoring_tools::AuthoringToolsQuery;
pub use compendium::CompendiumQuery;
pub use healthcheck::HealthcheckQuery;
pub use inventory::InventoryQuery;
pub use invite::InviteQuery;
pub use item::ItemQuery;
pub use legal::LegalDocumentQuery;
pub use lore::LoreQuery;
pub use lore_sync::LoreSyncQuery;
pub use moderation::ModerationQuery;
pub use play_pause::PlayPauseQuery;
pub use roll::RollQuery;
pub use scene::SceneQuery;
pub use standing::StandingQuery;
pub use user::UserQuery;
pub use world_content::WorldContentQuery;
pub use world_events_since::WorldEventsSinceQuery;
pub use world_statistics::WorldStatisticsQuery;
pub use world_sync_plan::WorldSyncPlanQuery;
