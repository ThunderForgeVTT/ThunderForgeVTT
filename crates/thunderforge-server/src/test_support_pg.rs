//! Spec 109: the test fixtures, through sqlx.
//!
//! The same names and arguments as the Diesel fixtures in `test_support`,
//! taking a [`TestDb`] where those take a Diesel connection, so a test
//! converts by changing its `use` line and `let mut conn = test_db();`:
//!
//! ```ignore
//! use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
//! let mut conn = test_db();
//! let owner = insert_test_user(&mut conn);
//! ```
//!
//! Synchronous, like the Diesel ones, so they work in a `#[test]` and in a
//! `#[tokio::test]` alike: each call runs on a connection of its own
//! (`db_sync`). When Diesel goes (T035) these become the only fixtures.

use uuid::Uuid;

use crate::compendium::origin::ContentOrigin;

/// The test database, for the fixtures below. Holds no connection: each
/// fixture opens its own, so one never outlives the runtime it was made in.
#[derive(Debug, Clone)]
pub struct TestDb {
    _private: (),
}

/// The test database (created and migrated on first use).
pub fn test_db() -> TestDb {
    let _ = super::test_database_url();
    TestDb { _private: () }
}

impl TestDb {
    /// Run `work` on a connection to the test database.
    pub fn run<T, F>(&mut self, work: F) -> T
    where
        T: Send + 'static,
        F: for<'c> FnOnce(
                &'c mut sqlx::PgConnection,
            )
                -> std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'c>>
            + Send
            + 'static,
    {
        super::db_sync(work)
    }
}

/// A throwaway user with a random username and email.
pub fn insert_test_user(db: &mut TestDb) -> Uuid {
    db.run(|c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let suffix = id.simple().to_string();
            sqlx::query!(
                "INSERT INTO users (id, username, password_hash, email) VALUES ($1, $2, $3, $4)",
                id,
                format!("test_user_{suffix}"),
                "not-a-real-hash",
                format!("test_{suffix}@example.invalid"),
            )
            .execute(c)
            .await
            .expect("failed to insert test user");
            id
        })
    })
}

/// A world created by `owner_id`, with no `world_members` row: `create_world`
/// writes none either (`auth::world_membership::require_world_member`).
pub fn insert_test_world(db: &mut TestDb, owner_id: Uuid) -> Uuid {
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO worlds (id, name, created_at, updated_at, created_by, updated_by)
                 VALUES ($1, $2, $3, $3, $4, $4)",
                id,
                format!("Test World {}", id.simple()),
                now,
                owner_id,
            )
            .execute(c)
            .await
            .expect("failed to insert test world");
            id
        })
    })
}

pub fn insert_test_scene(db: &mut TestDb, world_id: Uuid, owner_id: Uuid) -> Uuid {
    insert_test_scene_named(db, world_id, owner_id, "Test Scene")
}

/// `insert_test_scene` with a name: scene names are unique per world.
pub fn insert_test_scene_named(
    db: &mut TestDb,
    world_id: Uuid,
    owner_id: Uuid,
    name: &str,
) -> Uuid {
    let name = name.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO scenes (scene_id, world_id, name, type, grid_size, grid_type, width, height, owner_id)
                 VALUES ($1, $2, $3, 'battlemap', 5, 'square', 100, 100, $4)",
                id,
                world_id,
                name,
                owner_id,
            )
            .execute(c)
            .await
            .expect("failed to insert test scene");
            id
        })
    })
}

/// An accepted `world_members` row, as a completed invite leaves.
pub fn insert_test_world_member(db: &mut TestDb, world_id: Uuid, user_id: Uuid, role: &str) {
    let role = role.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_members (id, world_id, user_id, role, joined_at, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $5, $5)",
                Uuid::now_v7(),
                world_id,
                user_id,
                role,
                now,
            )
            .execute(c)
            .await
            .expect("failed to insert test world member");
        })
    })
}

pub fn remove_test_world_member(db: &mut TestDb, world_id: Uuid, user_id: Uuid) {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "DELETE FROM world_members WHERE world_id = $1 AND user_id = $2",
                world_id,
                user_id,
            )
            .execute(c)
            .await
            .expect("failed to remove test world member");
        })
    })
}

/// A visible (not GM-only) ability, as the column defaults leave it.
pub fn insert_test_ability(db: &mut TestDb, world_id: Uuid, created_by: Uuid) -> Uuid {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"INSERT INTO world_abilities (origin, world_id, name, classification, created_by, updated_by)
                   VALUES ($1, $2, 'Test Ability', 'spell', $3, $3)
                   RETURNING id"#,
                ContentOrigin::Authored as ContentOrigin,
                world_id,
                created_by,
            )
            .fetch_one(c)
            .await
            .expect("failed to insert test ability")
        })
    })
}

/// A minimal NPC actor in `scene_id`.
pub fn insert_test_actor(
    db: &mut TestDb,
    world_id: Uuid,
    scene_id: Uuid,
    created_by: Uuid,
) -> Uuid {
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type, game_system_id,
                     label, created_by, owned_by, is_public, is_npc, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, 'npc', 'dnd5e', 'Test Actor', $5, $5, false, true, $6, $6)",
                ContentOrigin::Authored as ContentOrigin,
                id,
                world_id,
                scene_id,
                created_by,
                now,
            )
            .execute(c)
            .await
            .expect("failed to insert test actor");
            id
        })
    })
}

pub fn insert_test_item(db: &mut TestDb, world_id: Uuid, created_by: Uuid) -> Uuid {
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_items (origin, id, world_id, name, created_by, created_at, updated_at)
                 VALUES ($1, $2, $3, 'Test Item', $4, $5, $5)",
                ContentOrigin::Authored as ContentOrigin,
                id,
                world_id,
                created_by,
                now,
            )
            .execute(c)
            .await
            .expect("failed to insert test item");
            id
        })
    })
}

/// A lore entry; the slug comes from the id, since slugs are unique per world.
pub fn insert_test_lore_entry(db: &mut TestDb, world_id: Uuid, created_by: Uuid) -> Uuid {
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_lore_entries (id, world_id, title, slug, content, created_by, created_at, updated_at)
                 VALUES ($1, $2, 'Test Lore Entry', $3, '', $4, $5, $5)",
                id,
                world_id,
                format!("test-lore-{}", id.simple()),
                created_by,
                now,
            )
            .execute(c)
            .await
            .expect("failed to insert test lore entry");
            id
        })
    })
}

/// An explicit grant at `level` on one row of each permissioned kind.
/// `world_lore_permissions` names its user column `world_member_user_id`.
pub fn grant_all_content_permissions(
    db: &mut TestDb,
    user_id: Uuid,
    actor_id: Uuid,
    item_id: Uuid,
    lore_entry_id: Uuid,
    ability_id: Uuid,
    level: &str,
) {
    let level = level.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $5)",
                Uuid::now_v7(),
                actor_id,
                user_id,
                level,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("failed to grant actor permission");
            sqlx::query!(
                "INSERT INTO world_item_permissions (id, item_id, user_id, level, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $5)",
                Uuid::now_v7(),
                item_id,
                user_id,
                level,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("failed to grant item permission");
            sqlx::query!(
                "INSERT INTO world_lore_permissions (id, lore_entry_id, world_member_user_id, level, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $5)",
                Uuid::now_v7(),
                lore_entry_id,
                user_id,
                level,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("failed to grant lore permission");
            sqlx::query!(
                "INSERT INTO world_ability_permissions (id, ability_id, user_id, level, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $5)",
                Uuid::now_v7(),
                ability_id,
                user_id,
                level,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("failed to grant ability permission");
        })
    })
}

/// A user's explicit grants in one world: `(actors, items, lore, abilities)`.
pub fn count_content_permissions(
    db: &mut TestDb,
    world_id: Uuid,
    user_id: Uuid,
) -> (i64, i64, i64, i64) {
    db.run(move |c| {
        Box::pin(async move {
            let row = sqlx::query!(
                r#"SELECT
                     (SELECT count(*) FROM world_actor_permissions p JOIN world_actors a ON a.id = p.actor_id
                        WHERE p.user_id = $2 AND a.world_id = $1) AS "actors!",
                     (SELECT count(*) FROM world_item_permissions p JOIN world_items i ON i.id = p.item_id
                        WHERE p.user_id = $2 AND i.world_id = $1) AS "items!",
                     (SELECT count(*) FROM world_lore_permissions p JOIN world_lore_entries l ON l.id = p.lore_entry_id
                        WHERE p.world_member_user_id = $2 AND l.world_id = $1) AS "lore!",
                     (SELECT count(*) FROM world_ability_permissions p JOIN world_abilities b ON b.id = p.ability_id
                        WHERE p.user_id = $2 AND b.world_id = $1) AS "abilities!""#,
                world_id,
                user_id,
            )
            .fetch_one(c)
            .await
            .expect("failed to count content permissions");
            (row.actors, row.items, row.lore, row.abilities)
        })
    })
}

/// Put the instance into a known admission policy (the seed is conditional,
/// so a test never relies on it).
pub fn set_instance_access_policy(db: &mut TestDb, policy: &str) {
    let policy = policy.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO instance_access_settings (id, access_policy) VALUES (1, $1)
                 ON CONFLICT (id) DO UPDATE SET access_policy = EXCLUDED.access_policy",
                policy,
            )
            .execute(c)
            .await
            .expect("Failed to set the instance access policy");
        })
    })
}

/// An instance invitation of the shape the test needs.
pub fn insert_test_instance_invitation(
    db: &mut TestDb,
    created_by: Uuid,
    max_uses: i32,
    expires_at: Option<chrono::NaiveDateTime>,
    revoked: bool,
) -> (Uuid, String) {
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let code = crate::graphql::share_codes::generate_link_code();
            sqlx::query!(
                "INSERT INTO instance_invitations (id, invite_code, max_uses, expires_at, revoked, created_by)
                 VALUES ($1, $2, $3, $4, $5, $6)",
                id,
                code,
                max_uses,
                expires_at,
                revoked,
                created_by,
            )
            .execute(c)
            .await
            .expect("Failed to insert the test instance invitation");
            (id, code)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sqlx fixtures leave the rows the Diesel ones do, so a test that
    /// moves from one to the other is testing the same thing.
    #[test]
    fn the_fixtures_build_a_world_with_content_and_grants() {
        if super::super::try_test_database_url().is_none() {
            return;
        }
        let mut conn = test_db();
        let owner = insert_test_user(&mut conn);
        let player = insert_test_user(&mut conn);
        let world = insert_test_world(&mut conn, owner);
        insert_test_world_member(&mut conn, world, player, "Player");
        let scene = insert_test_scene(&mut conn, world, owner);
        let _second = insert_test_scene_named(&mut conn, world, owner, "Second");
        let actor = insert_test_actor(&mut conn, world, scene, owner);
        let item = insert_test_item(&mut conn, world, owner);
        let lore = insert_test_lore_entry(&mut conn, world, owner);
        let ability = insert_test_ability(&mut conn, world, owner);
        grant_all_content_permissions(&mut conn, player, actor, item, lore, ability, "Viewer");
        assert_eq!(
            count_content_permissions(&mut conn, world, player),
            (1, 1, 1, 1)
        );
        remove_test_world_member(&mut conn, world, player);
        let (_, code) = insert_test_instance_invitation(&mut conn, owner, 1, None, false);
        assert!(!code.is_empty());
    }
}
