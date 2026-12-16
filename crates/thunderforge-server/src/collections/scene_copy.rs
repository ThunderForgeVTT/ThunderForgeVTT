//! Spec 026 T025: copying a scene, and deciding what a scene *is*.
//!
//! Nothing in this product had ever duplicated a scene before this — not
//! within a world, not across them. So the question "what comes with a scene"
//! had no precedent to follow and is answered here.
//!
//! # What is copied, and what is not
//!
//! | Table | Copied | Why |
//! |---|---|---|
//! | `scenes` | yes | the place itself |
//! | `scene_levels` | yes | the floors of the place; every copied row lands on the copy of the level it stood on |
//! | `walls` | yes | the shape of the place — SC-008a names it |
//! | `light_sources` | yes | how the place is lit — SC-008a names it |
//! | `shapes` | yes | drawn scenery, by the same argument |
//! | background asset | yes, **as a new row on the same `storage_path`** | see below |
//! | `tokens` | **no** | placed actors mid-play, not scenery |
//! | `fog_masks` | **no** | per-session play state: what one table has explored |
//! | `interactives` | **no** | wired to the source world's content |
//!
//! The line is *a place versus a session*. Copying tokens would drag actor
//! rows in as a side effect the collection's owner never chose, which
//! FR-014/FR-015 reject in favour of a declared loss. Copying fog would hand a
//! recipient someone else's exploration. Each omission becomes a fidelity
//! note (FR-015) rather than a silence.
//!
//! # The background image
//!
//! A **new `canvas_image_assets` row in the destination world, pointing at the
//! same `storage_path`**. This is the designed use of `storage/dedupe.rs`,
//! which states that each asset keeps its own row with its own `asset_id`,
//! `world_id`, `scene_id` and owner, that only `storage_path` is shared, and
//! that `assets_serve::canvas` authorises against the row it looked up. Two
//! worlds pointing at one object are still two independent permission checks.
//!
//! That satisfies three requirements at once: FR-019 and SC-008 (no additional
//! stored bytes), and FR-018 (the copy depends on the *object*, which is
//! instance-wide, not on the source world continuing to exist).
//!
//! **Nothing here deletes a stored object**, and nothing in this feature does.
//! `dedupe.rs` is explicit that a shared path is safe only while nothing
//! deletes, and that adding deletion means adding reference counting first.
//! Collections must not be the feature that quietly breaks that.

#[path = "scene_copy_pg.rs"]
mod pg;
pub use pg::copy_scene_pg;
