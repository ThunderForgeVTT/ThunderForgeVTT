//! What a viewer may know of an attack's parties (spec 046 FR-002a, contract §3,
//! research R8).
//!
//! Every seat is told an attack happened. Not every seat is told who made it,
//! or at what: a player who cannot see the ogre that swung at them, or from
//! whom the Game Master hid its name, reads "Unknown" — and the ogre's token
//! id, name and ability are not in the answer at all, rather than in it and
//! left undrawn. That is stricter than spec 045's tokens, which are sent and
//! not drawn, and it is deliberately so (research R8's consistency note).
//!
//! # Decided when the answer is built
//!
//! Not when the attack was made. The same attack reads differently to two
//! players, and differently to one player after they walk round the corner.
//! Nothing a redaction hides is ever stored anywhere a client can reach — the
//! event carries an id (contract §4) — so there is no copy to leak.
//!
//! # "Can see"
//!
//! A token is seen when any token the viewer controls (research R7) perceives
//! it under `thunderforge_canvas_core::vision::visibility_of` — the function
//! the engine hides tokens with — against the scene's walls, its lights (the
//! Game Master's and every carried one), its ambient light, and each eye's
//! own darkvision as its game system declares it (`vision_profiles`). A token
//! the viewer controls is always known to them: the target of an attack is
//! told what hit it, even when the attacker is "Unknown". A viewer with no
//! token in the scene sees nobody. A Game Master sees everyone.

use std::collections::{HashMap, HashSet};

use thunderforge_canvas_core::Vec2;
use thunderforge_canvas_core::lighting::LightSource;
use thunderforge_canvas_core::vision::{
    AmbientLight, Illumination, ResolvedLight, Rgb, Visibility, VisionProfile, visibility_of,
};
use thunderforge_canvas_core::wall::WallSet;
use uuid::Uuid;

/// What a viewer is told a redacted party is called.
pub const UNKNOWN: &str = "Unknown";

/// One side of an attack, as a viewer may know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Party {
    /// `None` when redacted, or when the token is gone.
    pub token_id: Option<Uuid>,
    pub label: String,
    pub redacted: bool,
}

impl Party {
    fn unknown() -> Self {
        Party {
            token_id: None,
            label: UNKNOWN.to_string(),
            redacted: true,
        }
    }
}

struct Placed {
    at: Vec2,
    /// Whether a player may read this token's name at all: its own switch,
    /// and the creature it stands for being one players may see.
    name_visible: bool,
}

/// A scene as one viewer sees it, loaded once and asked about many tokens.
pub struct SceneSight {
    runs_the_world: bool,
    controlled: HashSet<Uuid>,
    placed: HashMap<Uuid, Placed>,
    eyes: Vec<(Vec2, VisionProfile)>,
    lights: Vec<ResolvedLight>,
    walls: WallSet,
    ambient: AmbientLight,
}

/// The scene's ambient light, as `updateSceneAmbientLight` stores it.
fn ambient_from(stored: &str) -> AmbientLight {
    let level = match stored.trim().to_ascii_lowercase().as_str() {
        "dark" => Illumination::Dark,
        "dim" => Illumination::Dim,
        _ => Illumination::Bright,
    };
    AmbientLight { level, color: None }
}

fn resolved(light: &LightSource, at: Vec2) -> ResolvedLight {
    ResolvedLight {
        position: at,
        bright_radius: light.bright(),
        dim_radius: light.radius,
        color: light
            .color
            .as_deref()
            .and_then(Rgb::parse_hex)
            .unwrap_or(Rgb::WHITE),
        intensity: light.intensity,
        casts_shadows: light.casts_shadows,
    }
}

impl SceneSight {
    pub fn runs_the_world(&self) -> bool {
        self.runs_the_world
    }

    /// Whether the viewer controls this token.
    pub fn controls(&self, token_id: Uuid) -> bool {
        self.controlled.contains(&token_id)
    }

    /// Whether any of the viewer's tokens perceives this one.
    fn sees(&self, token_id: Uuid) -> bool {
        let Some(target) = self.placed.get(&token_id) else {
            return false;
        };
        self.eyes.iter().any(|(eye, vision)| {
            // A token never hides from its own square, as in the engine.
            eye.distance(target.at) <= f32::EPSILON
                || visibility_of(
                    *eye,
                    vision,
                    target.at,
                    &self.lights,
                    &self.walls,
                    self.ambient,
                ) != Visibility::Hidden
        })
    }

    /// Whether the viewer may be told which token this is (contract §3).
    pub fn may_know(&self, token_id: Option<Uuid>) -> bool {
        if self.runs_the_world {
            return true;
        }
        let Some(token_id) = token_id else {
            // A deleted token: nothing left to judge it by, so nothing told.
            return false;
        };
        if self.controlled.contains(&token_id) {
            return true;
        }
        let name_visible = self
            .placed
            .get(&token_id)
            .is_some_and(|placed| placed.name_visible);
        name_visible && self.sees(token_id)
    }

    /// One party of an attack, as this viewer may know it.
    pub fn party(&self, token_id: Option<Uuid>, label: &str) -> Party {
        if self.may_know(token_id) {
            Party {
                token_id,
                label: label.to_string(),
                redacted: false,
            }
        } else {
            Party::unknown()
        }
    }
}

/// Loading a viewer's sight of a scene.
#[path = "redaction_pg.rs"]
mod pg;
pub use pg::*;

#[cfg(test)]
#[path = "redaction_tests.rs"]
mod tests;
