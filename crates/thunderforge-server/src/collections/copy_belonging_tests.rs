//! Spec 132: where an actor belongs travels with a copy of it and with an
//! export, as words, and only as far as whoever takes it may read.

use super::*;

/// A home in lore everybody may read, and a faction only the owner may.
async fn belonging_of_the_source(s: &Source) {
    let pg = &s.state.pg;
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = 'location', title = 'Harrowmere', hidden = false
         WHERE id = $1",
        s.lore_id
    )
    .execute(pg)
    .await
    .expect("the town");
    let guild =
        crate::test_support::pg::insert_test_lore_entry(&mut test_db(), s.world_id, s.owner_id);
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = 'faction', title = 'The Quiet Hand', hidden = true
         WHERE id = $1",
        guild
    )
    .execute(pg)
    .await
    .expect("the guild");
    for (kind, entry) in [("home", s.lore_id), ("faction", guild)] {
        sqlx::query!(
            "INSERT INTO world_actor_affiliations (actor_id, kind, lore_entry_id)
             VALUES ($1, $2, $3)",
            s.actor_id,
            kind,
            entry
        )
        .execute(pg)
        .await
        .expect("belongs");
    }
}

#[tokio::test]
async fn a_shared_copy_takes_only_what_the_copier_may_read() {
    let s = source();
    belonging_of_the_source(&s).await;
    crate::test_support::pg::insert_test_world_member(
        &mut test_db(),
        s.world_id,
        s.recipient_id,
        "Player",
    );
    let code = share_of(&s, &everything(&s), "Belonging").await;
    let receipt = copy_shared_collection_to_world_impl(
        &s.state,
        s.recipient_id,
        false,
        code,
        s.destination_world_id,
    )
    .await
    .expect("copied");
    let copy = receipt
        .created
        .iter()
        .find(|c| c.member_type == "actor")
        .expect("the actor came along")
        .id;

    let kept = sqlx::query!(
        "SELECT kind, lore_entry_id, text FROM world_actor_affiliations WHERE actor_id = $1",
        copy
    )
    .fetch_all(&s.state.pg)
    .await
    .expect("what it kept");
    assert_eq!(kept.len(), 1, "nothing of a faction the copier can't read");
    assert_eq!(kept[0].kind, "home");
    assert_eq!(kept[0].lore_entry_id, None);
    assert_eq!(kept[0].text.as_deref(), Some("Harrowmere"));
}

#[tokio::test]
async fn an_export_says_where_a_character_belongs_as_far_as_its_owner_may_read() {
    let s = source();
    belonging_of_the_source(&s).await;
    let mut conn = s.state.pg.acquire().await.expect("connection");
    let export = |exported: crate::users::export_content::ExportedContent| {
        exported
            .actors
            .into_iter()
            .find(|a| a.id == s.actor_id)
            .map(|a| (a.home_town, a.faction))
            .expect("exported")
    };

    let exported = crate::users::export_content_pg::load_content_pg(&mut conn, s.owner_id)
        .await
        .expect("export");
    assert_eq!(
        export(exported),
        (
            Some("Harrowmere".to_owned()),
            Some("The Quiet Hand".to_owned())
        )
    );

    // Owned by a player who doesn't run the world.
    crate::test_support::pg::insert_test_world_member(
        &mut test_db(),
        s.world_id,
        s.recipient_id,
        "Player",
    );
    sqlx::query!(
        "UPDATE world_actors SET owned_by = $2 WHERE id = $1",
        s.actor_id,
        s.recipient_id
    )
    .execute(&mut *conn)
    .await
    .expect("handed over");
    let exported = crate::users::export_content_pg::load_content_pg(&mut conn, s.recipient_id)
        .await
        .expect("export");
    assert_eq!(export(exported), (Some("Harrowmere".to_owned()), None));
}
