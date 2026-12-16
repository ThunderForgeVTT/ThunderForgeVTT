//! Spec 109 (T022): the combat helpers a token's move and size go through.
//!
//! This module held sqlx copies of Area D's helpers until that area had its
//! own. What remains are names for those, kept while callers outside this
//! area still use the old paths (T035 removes the module).

pub(crate) use crate::auth::npc_visibility::readable_token_names_sync_pg as readable_token_names;
pub(crate) use crate::combat::budget::spend_for_move_logged_pg as spend_for_move_logged;
pub(crate) use crate::combat::size::footprints_in_scene_pg as footprints_in_scene;
pub(crate) use crate::combat::turn::turn_check_pg as turn_check;
