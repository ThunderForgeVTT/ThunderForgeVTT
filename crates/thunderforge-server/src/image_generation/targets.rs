//! What a picture is for, and who may ask for one: exactly the target's own
//! upload check, nothing looser and nothing extra (plan.md, Constitution III).
//!
//! | Kind | Check | Roles |
//! |---|---|---|
//! | lore entry | `authorize_lore_image_upload` (Editor, not paused) | none, `cover`, `lead` |
//! | actor | `authorize_actor_image_upload` (incl. a player's own character and the world's withholding of player art) | `portrait`, `token` |
//! | world | `authorize_world_image_upload` (whoever runs it, not paused) | `icon`, `header`, `background`, `map` |
//! | actor sheet | the actor's own check, as for its portrait (spec 129) | none |
//! | place view | the lore entry's own check, for a location (spec 129) | none |
//! | scene | `authorize_canvas_image_upload` (a member, not paused) | none; `background` also needs the Game Master |

use async_graphql::{Enum, Error, ErrorExtensions, Result as GraphQLResult};
use uuid::Uuid;

use crate::graphql::mutations_actor_images::authorize_actor_image_upload;
use crate::graphql::mutations_assets::authorize_canvas_image_upload;
use crate::graphql::mutations_lore_images::authorize_lore_image_upload;
use crate::graphql::mutations_world_images::{WorldImageRole, authorize_world_image_upload};
use crate::state::AppState;
use crate::storage::transcode::{MAX_LORE_IMAGE_UPLOAD_BYTES, MAX_UPLOAD_BYTES};

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
#[graphql(name = "ImageGenerationTargetKind")]
pub enum TargetKind {
    LoreEntry,
    Actor,
    World,
    Scene,
    /// A character's reference sheet; the id is the character.
    ActorSheet,
    /// One view of a location; the id is the view.
    PlaceView,
}

impl TargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TargetKind::LoreEntry => "lore_entry",
            TargetKind::Actor => "actor",
            TargetKind::World => "world",
            TargetKind::Scene => "scene",
            TargetKind::ActorSheet => "actor_sheet",
            TargetKind::PlaceView => "place_view",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "lore_entry" => TargetKind::LoreEntry,
            "actor" => TargetKind::Actor,
            "world" => TargetKind::World,
            "scene" => TargetKind::Scene,
            "actor_sheet" => TargetKind::ActorSheet,
            "place_view" => TargetKind::PlaceView,
            _ => return None,
        })
    }
}

#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
#[graphql(name = "ImageShape")]
pub enum Shape {
    Square,
    Portrait,
    Landscape,
    Wide,
}

impl Shape {
    pub fn as_str(self) -> &'static str {
        match self {
            Shape::Square => "square",
            Shape::Portrait => "portrait",
            Shape::Landscape => "landscape",
            Shape::Wide => "wide",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "square" => Shape::Square,
            "portrait" => Shape::Portrait,
            "landscape" => Shape::Landscape,
            "wide" => Shape::Wide,
            _ => return None,
        })
    }

    /// Width and height in pixels.
    pub fn size(self) -> (i32, i32) {
        match self {
            Shape::Square => (1024, 1024),
            Shape::Portrait => (832, 1216),
            Shape::Landscape => (1216, 832),
            Shape::Wide => (1344, 768),
        }
    }

    pub const ALL: [Shape; 4] = [
        Shape::Square,
        Shape::Portrait,
        Shape::Landscape,
        Shape::Wide,
    ];
}

/// One target: a kind, an id and, where the kind has them, a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub kind: TargetKind,
    pub id: Uuid,
    pub role: Option<String>,
}

fn refused(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(message.into()).extend_with(move |_, ext| ext.set("code", code))
}

impl Target {
    /// Checks the role fits the kind. Refuses `BAD_TARGET` otherwise.
    pub fn new(kind: TargetKind, id: Uuid, role: Option<String>) -> GraphQLResult<Self> {
        let role = role
            .map(|r| r.trim().to_ascii_lowercase())
            .filter(|r| !r.is_empty());
        let ok = match (kind, role.as_deref()) {
            (TargetKind::Actor, Some("portrait" | "token")) => true,
            (TargetKind::World, Some(r)) => WorldImageRole::parse(r).is_some(),
            (TargetKind::LoreEntry, None | Some("cover" | "lead")) => true,
            (TargetKind::Scene, None | Some("background")) => true,
            (TargetKind::ActorSheet | TargetKind::PlaceView, None) => true,
            _ => false,
        };
        if !ok {
            return Err(refused(
                "BAD_TARGET",
                match kind {
                    TargetKind::Actor => "A character's picture needs a role: portrait or token",
                    TargetKind::World => {
                        "A world's picture needs a role: icon, header, background or map"
                    }
                    TargetKind::LoreEntry => "A lore entry's role is cover, lead or none",
                    TargetKind::Scene => "A scene's role is background or none",
                    TargetKind::ActorSheet | TargetKind::PlaceView => {
                        "A reference picture has no role"
                    }
                },
            ));
        }
        Ok(Self { kind, id, role })
    }

    /// The shape a picture for this target takes unless asked otherwise.
    pub fn default_shape(&self) -> Shape {
        match (self.kind, self.role.as_deref()) {
            (TargetKind::Actor, Some("portrait")) => Shape::Portrait,
            (TargetKind::LoreEntry, Some("cover")) | (TargetKind::World, Some("header")) => {
                Shape::Wide
            }
            (TargetKind::Scene, Some("background"))
            | (TargetKind::ActorSheet | TargetKind::PlaceView, _) => Shape::Landscape,
            _ => Shape::Square,
        }
    }

    /// The most bytes the target's own upload takes.
    pub fn max_bytes(&self) -> usize {
        match self.kind {
            TargetKind::Scene => MAX_UPLOAD_BYTES,
            _ => MAX_LORE_IMAGE_UPLOAD_BYTES,
        }
    }

    /// Whether accepting a picture puts it straight in the target's role.
    pub fn attaches_on_accept(&self) -> bool {
        self.role.is_some() || self.is_reference()
    }

    /// Whether the picture is itself something to paint from (spec 129).
    pub fn is_reference(&self) -> bool {
        matches!(self.kind, TargetKind::ActorSheet | TargetKind::PlaceView)
    }
}

/// The world a target belongs to, or `NOT_FOUND`.
pub async fn world_of(state: &AppState, target: &Target) -> GraphQLResult<Uuid> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to reach the database"))?;
    let world = match target.kind {
        TargetKind::World => {
            sqlx::query_scalar!("SELECT id FROM worlds WHERE id = $1", target.id)
                .fetch_optional(&mut *conn)
                .await
        }
        TargetKind::Actor | TargetKind::ActorSheet => {
            sqlx::query_scalar!("SELECT world_id FROM world_actors WHERE id = $1", target.id)
                .fetch_optional(&mut *conn)
                .await
        }
        TargetKind::LoreEntry => {
            sqlx::query_scalar!(
                "SELECT world_id FROM world_lore_entries WHERE id = $1",
                target.id
            )
            .fetch_optional(&mut *conn)
            .await
        }
        TargetKind::Scene => {
            sqlx::query_scalar!("SELECT world_id FROM scenes WHERE scene_id = $1", target.id)
                .fetch_optional(&mut *conn)
                .await
        }
        TargetKind::PlaceView => {
            sqlx::query_scalar!(
                "SELECT e.world_id FROM lore_place_views v
                 JOIN world_lore_entries e ON e.id = v.lore_entry_id WHERE v.id = $1",
                target.id
            )
            .fetch_optional(&mut *conn)
            .await
        }
    }
    .map_err(|_| Error::new("Failed to reach the database"))?;
    world.ok_or_else(|| refused("NOT_FOUND", "That picture's target was not found"))
}

/// May `user_id` put a picture on `target` now: its own upload check, and
/// for a scene's background the Game Master too. Takes and drops its own
/// connections; call it holding none.
pub async fn authorize(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    target: &Target,
    world_id: Uuid,
) -> GraphQLResult<()> {
    match target.kind {
        TargetKind::LoreEntry => authorize_lore_image_upload(state, user_id, is_admin, target.id)
            .await
            .map_err(crate::graphql::mutations_lore_images::to_graphql_error),
        TargetKind::Actor => {
            let role = target.role.as_deref().unwrap_or_default();
            authorize_actor_image_upload(state, user_id, is_admin, target.id, role)
                .await
                .map_err(crate::graphql::mutations_actor_images::to_graphql_error)
        }
        // A sheet is part of the character's look: its portrait's own check.
        TargetKind::ActorSheet => {
            authorize_actor_image_upload(state, user_id, is_admin, target.id, "portrait")
                .await
                .map_err(crate::graphql::mutations_actor_images::to_graphql_error)
        }
        TargetKind::PlaceView => {
            let mut conn = crate::db::acquire(&state.pg)
                .await
                .map_err(|_| Error::new("Failed to reach the database"))?;
            let entry = sqlx::query!(
                "SELECT e.id, e.kind FROM lore_place_views v
                 JOIN world_lore_entries e ON e.id = v.lore_entry_id WHERE v.id = $1",
                target.id
            )
            .fetch_optional(&mut *conn)
            .await
            .map_err(|_| Error::new("Failed to reach the database"))?
            .ok_or_else(|| refused("NOT_FOUND", "That picture's target was not found"))?;
            drop(conn);
            authorize_lore_image_upload(state, user_id, is_admin, entry.id)
                .await
                .map_err(crate::graphql::mutations_lore_images::to_graphql_error)?;
            if entry.kind.as_deref() != Some(crate::picture_references::PLACE_KIND) {
                return Err(refused("NOT_A_PLACE", "Only a location can have views"));
            }
            Ok(())
        }
        TargetKind::World => authorize_world_image_upload(state, user_id, is_admin, target.id)
            .await
            .map_err(crate::graphql::mutations_world_images::world_image_error),
        TargetKind::Scene => {
            authorize_canvas_image_upload(state, user_id, world_id)
                .await
                .map_err(crate::graphql::mutations_assets::to_graphql_error)?;
            if target.role.as_deref() == Some("background") {
                let mut conn = crate::db::acquire(&state.pg)
                    .await
                    .map_err(|_| Error::new("Failed to reach the database"))?;
                let gm = crate::auth::world_membership::is_dm_of_scene_pg(
                    &mut conn, user_id, is_admin, target.id,
                )
                .await
                .map_err(|_| Error::new("Failed to reach the database"))?;
                if !gm {
                    return Err(refused(
                        "FORBIDDEN",
                        "Only the Game Master may change a scene's background",
                    ));
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn roles_fit_their_kind() {
        let id = Uuid::nil();
        assert!(Target::new(TargetKind::Actor, id, Some("portrait".into())).is_ok());
        assert!(Target::new(TargetKind::Actor, id, None).is_err());
        assert!(Target::new(TargetKind::World, id, Some("map".into())).is_ok());
        assert!(Target::new(TargetKind::World, id, Some("cover".into())).is_err());
        assert!(Target::new(TargetKind::LoreEntry, id, None).is_ok());
        assert!(Target::new(TargetKind::LoreEntry, id, Some("Cover".into())).is_ok());
        assert!(Target::new(TargetKind::Scene, id, Some("pasted".into())).is_err());
    }

    #[test]
    fn a_reference_picture_has_no_role() {
        for kind in [TargetKind::ActorSheet, TargetKind::PlaceView] {
            assert_eq!(TargetKind::parse(kind.as_str()), Some(kind));
            assert!(Target::new(kind, Uuid::nil(), Some("portrait".into())).is_err());
            let target = Target::new(kind, Uuid::nil(), None).unwrap();
            assert!(target.is_reference() && target.attaches_on_accept());
            assert_eq!(target.default_shape(), Shape::Landscape);
        }
    }

    #[test]
    fn default_shapes() {
        let t = |k, r: Option<&str>| Target::new(k, Uuid::nil(), r.map(str::to_owned)).unwrap();
        assert_eq!(
            t(TargetKind::Actor, Some("portrait")).default_shape(),
            Shape::Portrait
        );
        assert_eq!(
            t(TargetKind::Actor, Some("token")).default_shape(),
            Shape::Square
        );
        assert_eq!(
            t(TargetKind::LoreEntry, Some("cover")).default_shape(),
            Shape::Wide
        );
        assert_eq!(
            t(TargetKind::World, Some("header")).default_shape(),
            Shape::Wide
        );
        assert_eq!(
            t(TargetKind::Scene, Some("background")).default_shape(),
            Shape::Landscape
        );
        assert_eq!(
            t(TargetKind::World, Some("icon")).default_shape(),
            Shape::Square
        );
        assert_eq!(Shape::Wide.size(), (1344, 768));
    }
}
