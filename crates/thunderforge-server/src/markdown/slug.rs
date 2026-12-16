//! Spec 012 (research.md §3): title → urlified slug, disambiguated on
//! collision within a world. No general-purpose slugify utility existed
//! anywhere in this codebase before this feature (only
//! `game_systems.slug`, a manually-assigned package identifier,
//! unrelated) — the `slug` crate handles Unicode-to-ASCII transliteration
//! correctly, which a hand-rolled regex would not (FR-012, FR-013).

use uuid::Uuid;

/// Pure title → slug transliteration (no DB access, no disambiguation).
pub fn slugify_title(title: &str) -> String {
    let slug = slug::slugify(title);
    if slug.is_empty() {
        "entry".to_string()
    } else {
        slug
    }
}

/// Computes a slug for `title` that is unique within `world_id`,
/// appending the first free numeric suffix (`-2`, `-3`, ...) on
/// collision (FR-013). `exclude_entry_id` excludes one entry's own
/// existing row from the collision check — pass the entry's own id when
/// regenerating its slug on a title change (FR-014), so an entry never
/// collides with its own prior slug.
pub async fn unique_slug_for_world_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    title: &str,
    exclude_entry_id: Option<Uuid>,
) -> Result<String, sqlx::Error> {
    let base = slugify_title(title);
    let mut candidate = base.clone();
    let mut suffix = 2;

    loop {
        // `id IS DISTINCT FROM NULL` holds for every row: no exclusion when
        // there is no entry to exclude.
        let exists = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                 SELECT 1 FROM world_lore_entries
                 WHERE world_id = $1 AND slug = $2 AND id IS DISTINCT FROM $3
               ) AS "exists!""#,
            world_id,
            candidate,
            exclude_entry_id,
        )
        .fetch_one(&mut *conn)
        .await?;
        if !exists {
            return Ok(candidate);
        }

        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pg::{insert_test_user, insert_test_world, test_db};
    use crate::test_support::test_app_state;

    #[test]
    fn slugify_title_ascii_folds_and_kebab_cases() {
        assert_eq!(
            slugify_title("Ancient Ruins of Veldrath"),
            "ancient-ruins-of-veldrath"
        );
        assert_eq!(slugify_title("Château Noir"), "chateau-noir");
    }

    #[test]
    fn slugify_title_falls_back_for_empty_result() {
        // A title of only symbols/whitespace transliterates to nothing;
        // fall back to a non-empty placeholder rather than an empty slug.
        assert_eq!(slugify_title("!!!"), "entry");
    }

    async fn insert_entry_with_slug(
        conn: &mut sqlx::PgConnection,
        world_id: Uuid,
        created_by: Uuid,
        slug: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let now = chrono::Utc::now().naive_utc();
        sqlx::query!(
            "INSERT INTO world_lore_entries
                 (id, world_id, title, slug, content, created_by, created_at, updated_at)
             VALUES ($1, $2, 'Whatever', $3, '', $4, $5, $5)",
            id,
            world_id,
            slug,
            created_by,
            now,
        )
        .execute(&mut *conn)
        .await
        .expect("failed to insert test lore entry");
        id
    }

    /// FR-013: a colliding slug is disambiguated with a numeric suffix.
    #[tokio::test]
    async fn disambiguates_colliding_slug_with_numeric_suffix() {
        let state = test_app_state();
        let mut db = test_db();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        insert_entry_with_slug(&mut conn, world_id, owner_id, "ancient-ruins").await;

        let slug = unique_slug_for_world_pg(&mut conn, world_id, "Ancient Ruins", None)
            .await
            .expect("slug generation should succeed");
        assert_eq!(slug, "ancient-ruins-2");

        insert_entry_with_slug(&mut conn, world_id, owner_id, "ancient-ruins-2").await;
        let slug = unique_slug_for_world_pg(&mut conn, world_id, "Ancient Ruins", None)
            .await
            .expect("slug generation should succeed");
        assert_eq!(slug, "ancient-ruins-3");
    }

    /// FR-014: regenerating an entry's own slug excludes its own existing
    /// row from the collision check, so re-saving the same title doesn't
    /// spuriously disambiguate against itself.
    #[tokio::test]
    async fn excludes_own_entry_from_collision_check() {
        let state = test_app_state();
        let mut db = test_db();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let owner_id = insert_test_user(&mut db);
        let world_id = insert_test_world(&mut db, owner_id);
        let entry_id = insert_entry_with_slug(&mut conn, world_id, owner_id, "ancient-ruins").await;

        let slug = unique_slug_for_world_pg(&mut conn, world_id, "Ancient Ruins", Some(entry_id))
            .await
            .expect("slug generation should succeed");
        assert_eq!(
            slug, "ancient-ruins",
            "an entry's own slug must not collide with itself"
        );
    }

    /// Slugs are scoped per-world — the same title in two different
    /// worlds does not disambiguate against each other.
    #[tokio::test]
    async fn slugs_are_scoped_per_world() {
        let state = test_app_state();
        let mut db = test_db();
        let mut conn = crate::db::acquire(&state.pg).await.unwrap();
        let owner_id = insert_test_user(&mut db);
        let world_a = insert_test_world(&mut db, owner_id);
        let world_b = insert_test_world(&mut db, owner_id);
        insert_entry_with_slug(&mut conn, world_a, owner_id, "ancient-ruins").await;

        let slug = unique_slug_for_world_pg(&mut conn, world_b, "Ancient Ruins", None)
            .await
            .expect("slug generation should succeed");
        assert_eq!(
            slug, "ancient-ruins",
            "a different world's same title must not collide"
        );
    }
}
