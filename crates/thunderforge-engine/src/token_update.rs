//! Where a token stands and what it shows, applied to one that already exists.

use super::*;

/// The part of an `upsert_token` that lands on a token's own `Transform` and
/// `Sprite`. What the payload left out (`None`) keeps what the token has.
pub(crate) struct TokenPlacement {
    at: Vec3,
    scale: Option<f32>,
    rotation: Option<f32>,
    art: Option<Handle<Image>>,
}

impl TokenPlacement {
    pub(crate) fn of(token: &WorldTokenPayload, art: Option<Handle<Image>>) -> Self {
        Self {
            at: Vec3::new(token.x, token.y, token.z),
            scale: token.scale,
            rotation: token.rotation,
            art,
        }
    }

    /// Queued behind the token's own spawn, never written through a query: a
    /// token created earlier in the same frame is not in the world yet, so a
    /// query finds nothing and the move would be lost.
    pub(crate) fn queue(self, token: &mut EntityCommands) {
        token.queue(move |mut token: EntityWorldMut| self.write(&mut token));
    }

    fn write(self, token: &mut EntityWorldMut) {
        if let Some(mut transform) = token.get_mut::<Transform>() {
            transform.translation = self.at;
            if let Some(scale) = self.scale {
                transform.scale = Vec3::splat(scale);
            }
            if let Some(rotation) = self.rotation {
                transform.rotation = Quat::from_rotation_z(rotation);
            }
        }
        // Guarded on the handle: `Sprite` is change-detected, and assigning
        // an identical one would re-extract the token to the render world
        // for nothing.
        if let Some(art) = self.art
            && let Some(mut sprite) = token.get_mut::<Sprite>()
            && sprite.image != art
        {
            put_art(&mut sprite, art);
        }
    }
}

#[cfg(test)]
mod token_update_tests {
    use super::*;
    use serde_json::{Value, json};

    fn upsert(token: Value) {
        let token = serde_json::from_value(token).expect("a token payload");
        external_command_queue()
            .lock()
            .unwrap()
            .push(ExternalCommand::UpsertToken { token });
    }

    fn token(app: &mut App, id: &str) -> (Transform, Sprite) {
        let entity = app.world().resource::<TokenEntities>().0[id];
        let world = app.world();
        (
            *world.get::<Transform>(entity).unwrap(),
            world.get::<Sprite>(entity).unwrap().clone(),
        )
    }

    /// The page's "Start over" and the steps after it can all arrive before
    /// the engine's next frame. One test, as the command queue is the
    /// process's own.
    #[test]
    fn a_token_spawned_and_moved_in_one_frame_ends_where_it_was_sent() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<ActiveWorld>()
            .init_resource::<TokenEntities>()
            .add_systems(Update, apply_external_commands);

        // New, then moved, turned, resized and given art, in one frame.
        upsert(json!({"id": "hero", "x": 256.0, "y": 448.0, "z": 2.0}));
        upsert(json!({"id": "hero", "x": 256.0, "y": 192.0, "z": 2.0}));
        upsert(json!({
            "id": "hero", "x": 256.0, "y": 64.0, "z": 3.0,
            "scale": 2.0, "rotation": 1.0, "photoUrl": "room/hero.webp",
        }));
        // A last move that says nothing about the rest leaves it alone.
        upsert(json!({"id": "hero", "x": 384.0, "y": 64.0, "z": 3.0}));
        app.update();

        let (at, sprite) = token(&mut app, "hero");
        assert_eq!(at.translation, Vec3::new(384.0, 64.0, 3.0));
        assert_eq!(at.scale, Vec3::splat(2.0));
        assert_eq!(at.rotation, Quat::from_rotation_z(1.0));
        assert_ne!(sprite.image, Handle::default());
        assert_eq!(sprite.color, Color::WHITE);

        // Taken away, brought back and moved, in one frame.
        external_command_queue()
            .lock()
            .unwrap()
            .push(ExternalCommand::RemoveToken {
                token_id: "hero".into(),
            });
        upsert(json!({"id": "hero", "x": 256.0, "y": 448.0, "z": 2.0}));
        upsert(json!({"id": "hero", "x": 256.0, "y": 64.0, "z": 2.0}));
        app.update();
        let (at, _) = token(&mut app, "hero");
        assert_eq!(at.translation, Vec3::new(256.0, 64.0, 2.0));

        // A token already on the board moves as it always did.
        upsert(json!({"id": "hero", "x": 0.0, "y": 0.0, "z": 2.0}));
        app.update();
        let (at, _) = token(&mut app, "hero");
        assert_eq!(at.translation, Vec3::new(0.0, 0.0, 2.0));
    }
}
