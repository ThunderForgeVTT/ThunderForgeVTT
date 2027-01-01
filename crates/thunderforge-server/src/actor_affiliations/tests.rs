//! Who may set where an actor belongs, and who gets to know (spec 132).

use super::*;
use crate::graphql::mutations_actor_affiliations::{
    SetActorsAffiliationInput, set_actors_affiliation_impl,
};
use crate::graphql::queries::actors_of_lore_entry::actors_of_lore_entry_impl;
use crate::state::AppState;
use crate::test_support::pg::{
    insert_test_lore_entry, insert_test_scene, insert_test_user, insert_test_world,
    insert_test_world_member, test_db,
};
use crate::test_support::{pool_of_one, test_app_state};

const NO_SUCH_ENTRY: &str = "Choose a place or faction from this world's lore";

struct Table {
    state: AppState,
    gm: Uuid,
    world: Uuid,
    scene: Uuid,
    player: Uuid,
}

/// A table with one player.
async fn a_table() -> Table {
    let state = test_app_state();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");
    Table {
        state,
        gm,
        world,
        scene,
        player,
    }
}

impl Table {
    async fn actor(&self, actor_type: &str, visible: bool) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_actors
                 (origin, id, world_id, scene_id, actor_type, game_system_id, label,
                  created_by, owned_by, is_public, is_npc, available_for_claim,
                  visible_to_players, created_at, updated_at)
             VALUES ('Authored', $1, $2, $3, $4, 'generic', 'Somebody', $5, $5, false, $6, $7,
                     $8, $9, $9)",
            id,
            self.world,
            self.scene,
            actor_type,
            self.gm,
            actor_type == "npc",
            actor_type != "npc",
            visible,
            chrono::Utc::now().naive_utc() - chrono::Duration::days(1),
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        id
    }

    /// A character the player plays.
    async fn played(&self) -> Uuid {
        let id = self.actor("character", true).await;
        crate::graphql::mutations_actor_claims::claim_actor_impl(
            &self.state,
            self.player,
            self.world,
            id,
        )
        .await
        .expect("the player takes the character");
        id
    }

    async fn entry(&self, kind: &str, title: &str, hidden: bool) -> Uuid {
        let id = insert_test_lore_entry(&mut test_db(), self.world, self.gm);
        sqlx::query!(
            "UPDATE world_lore_entries SET kind = $2, title = $3, hidden = $4 WHERE id = $1",
            id,
            kind,
            title,
            hidden
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        id
    }

    async fn set(
        &self,
        user: Uuid,
        actors: &[Uuid],
        kind: AffiliationKind,
        entry: Option<Uuid>,
        text: Option<&str>,
    ) -> Result<Vec<Uuid>, String> {
        set_actors_affiliation_impl(
            &self.state,
            Viewer::caller(user, false),
            SetActorsAffiliationInput {
                actor_ids: actors.to_vec(),
                kind,
                lore_entry_id: entry,
                text: text.map(str::to_owned),
            },
        )
        .await
        .map_err(|e| e.message)
    }

    async fn home(&self, user: Uuid, actor: Uuid) -> Option<ActorAffiliation> {
        let mut conn = self.state.pg.acquire().await.unwrap();
        belonging_pg(&mut conn, Viewer::caller(user, false), self.world, &[actor])
            .await
            .unwrap()
            .remove(&actor)
            .and_then(|b| b.home_town)
    }

    async fn rows(&self, actor: Uuid) -> i64 {
        sqlx::query_scalar!(
            r#"SELECT count(*) AS "n!" FROM world_actor_affiliations WHERE actor_id = $1"#,
            actor
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn the_gm_sets_replaces_and_clears_for_several_at_once() {
    let t = a_table().await;
    let (a, b) = (t.actor("npc", true).await, t.actor("character", true).await);
    let town = t.entry("location", "Harrowmere", false).await;

    let set = t
        .set(t.gm, &[a, b, a], AffiliationKind::Home, Some(town), None)
        .await
        .unwrap();
    assert_eq!(set.len(), 2, "naming one twice sets it once");
    for actor in [a, b] {
        let home = t.home(t.gm, actor).await.unwrap();
        assert_eq!(home.text, "Harrowmere");
        assert_eq!(home.lore_entry_id, Some(town));
        assert!(home.lore_slug.is_some());
    }

    t.set(
        t.gm,
        &[a],
        AffiliationKind::Home,
        None,
        Some("  The \n old  mill "),
    )
    .await
    .unwrap();
    let home = t.home(t.gm, a).await.unwrap();
    assert_eq!(
        (home.text.as_str(), home.lore_entry_id),
        ("The old mill", None)
    );

    t.set(t.gm, &[a, b], AffiliationKind::Home, None, Some("  "))
        .await
        .unwrap();
    assert_eq!(t.rows(a).await + t.rows(b).await, 0);
}

#[tokio::test]
async fn a_player_sets_only_the_character_they_play() {
    let t = a_table().await;
    let mine = t.played().await;
    let other = t.actor("character", true).await;
    let npc = t.actor("npc", true).await;
    let secret = t.actor("npc", false).await;
    let faction = AffiliationKind::Faction;

    t.set(
        t.player,
        &[mine],
        AffiliationKind::Home,
        None,
        Some("Harrowmere"),
    )
    .await
    .unwrap();
    t.set(t.player, &[mine], faction, None, Some("Lantern Guard"))
        .await
        .unwrap();
    assert_eq!(t.rows(mine).await, 2);

    for actors in [vec![other], vec![npc], vec![mine, other]] {
        let refused = t
            .set(t.player, &actors, faction, None, Some("Mine now"))
            .await;
        assert!(refused.unwrap_err().contains("the character you play"));
    }
    // A hidden NPC and one that never was get the same words.
    for actor in [secret, Uuid::now_v7()] {
        let refused = t
            .set(t.player, &[mine, actor], faction, None, Some("x"))
            .await;
        assert_eq!(refused.unwrap_err(), "Actor not found");
    }
    assert_eq!(
        t.rows(other).await + t.rows(npc).await + t.rows(secret).await,
        0
    );
}

#[tokio::test]
async fn somebody_from_outside_the_world_learns_nothing() {
    let t = a_table().await;
    let actor = t.actor("character", true).await;
    let town = t.entry("location", "Harrowmere", false).await;
    t.set(t.gm, &[actor], AffiliationKind::Home, Some(town), None)
        .await
        .unwrap();
    let stranger = insert_test_user(&mut test_db());

    let refused = t
        .set(stranger, &[actor], AffiliationKind::Home, None, Some("x"))
        .await;
    assert_eq!(refused.unwrap_err(), "Actor not found");
    assert_eq!(t.home(stranger, actor).await, None);
    let viewer = Viewer::caller(stranger, false);
    assert!(
        actors_of_lore_entry_impl(&t.state, viewer, t.world, town)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_entry_that_does_not_fit_is_refused_in_one_and_the_same_way() {
    let t = a_table().await;
    let mine = t.played().await;
    let elsewhere = a_table().await;
    let hidden = t.entry("location", "The Sunken Vault", true).await;
    let faction = t.entry("faction", "Lantern Guard", false).await;
    let foreign = elsewhere.entry("location", "Far Away", false).await;

    for entry in [hidden, faction, foreign, Uuid::now_v7()] {
        let refused = t
            .set(t.player, &[mine], AffiliationKind::Home, Some(entry), None)
            .await;
        assert_eq!(refused.unwrap_err(), NO_SUCH_ENTRY);
    }
    // The Game Master reads the hidden one, so may pick it.
    t.set(t.gm, &[mine], AffiliationKind::Home, Some(hidden), None)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_player_never_learns_of_a_home_they_may_not_read() {
    let t = a_table().await;
    let mine = t.played().await;
    let vault = t.entry("location", "The Sunken Vault", true).await;
    t.set(t.gm, &[mine], AffiliationKind::Home, Some(vault), None)
        .await
        .unwrap();

    assert_eq!(t.home(t.gm, mine).await.unwrap().text, "The Sunken Vault");
    assert_eq!(t.home(t.player, mine).await, None);
}

#[tokio::test]
async fn a_rename_and_a_new_kind_are_followed_and_a_deletion_clears() {
    let t = a_table().await;
    let actor = t.actor("npc", true).await;
    let town = t.entry("location", "Harrowmere", false).await;
    t.set(t.gm, &[actor], AffiliationKind::Home, Some(town), None)
        .await
        .unwrap();

    sqlx::query!(
        "UPDATE world_lore_entries SET title = 'New Harrowmere', kind = 'faction' WHERE id = $1",
        town
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    assert_eq!(t.home(t.gm, actor).await.unwrap().text, "New Harrowmere");

    sqlx::query!("DELETE FROM world_lore_entries WHERE id = $1", town)
        .execute(&t.state.pg)
        .await
        .unwrap();
    assert_eq!(t.rows(actor).await, 0);
}

#[tokio::test]
async fn a_bad_list_or_text_is_refused() {
    let t = a_table().await;
    let actor = t.actor("npc", true).await;
    let elsewhere = a_table().await;
    let foreign = elsewhere.actor("npc", true).await;
    let town = t.entry("location", "Harrowmere", false).await;
    let home = AffiliationKind::Home;

    assert!(t.set(t.gm, &[], home, None, Some("x")).await.is_err());
    let many: Vec<Uuid> = (0..201).map(|_| Uuid::now_v7()).collect();
    assert_eq!(
        t.set(t.gm, &many, home, None, Some("x")).await.unwrap_err(),
        "Choose 1 to 200 actors"
    );
    assert_eq!(
        t.set(t.gm, &[actor, foreign], home, None, Some("x"))
            .await
            .unwrap_err(),
        "Actor not found"
    );
    assert!(
        t.set(t.gm, &[actor], home, Some(town), Some("x"))
            .await
            .is_err()
    );
    let long = "é".repeat(MAX_TEXT + 1);
    assert!(
        t.set(t.gm, &[actor], home, None, Some(&long))
            .await
            .is_err()
    );
    t.set(t.gm, &[actor], home, None, Some(&long[..MAX_TEXT * 2]))
        .await
        .expect("120 characters fit, however many bytes");
    assert_eq!(t.rows(actor).await, 1);
}

#[tokio::test]
async fn an_entry_lists_only_the_actors_the_viewer_may_see() {
    let t = a_table().await;
    let (seen, secret) = (t.actor("npc", true).await, t.actor("npc", false).await);
    let town = t.entry("location", "Harrowmere", false).await;
    let vault = t.entry("location", "The Sunken Vault", true).await;
    t.set(
        t.gm,
        &[seen, secret],
        AffiliationKind::Home,
        Some(town),
        None,
    )
    .await
    .unwrap();

    let ids = async |user: Uuid| -> Vec<Uuid> {
        actors_of_lore_entry_impl(&t.state, Viewer::caller(user, false), t.world, town)
            .await
            .unwrap()
            .into_iter()
            .map(|a| a.actor_id)
            .collect()
    };
    assert_eq!(ids(t.gm).await.len(), 2);
    assert_eq!(ids(t.player).await, vec![seen]);

    let refused =
        actors_of_lore_entry_impl(&t.state, Viewer::caller(t.player, false), t.world, vault).await;
    assert_eq!(refused.unwrap_err().message, "Lore entry not found");
}

#[tokio::test]
async fn a_copy_takes_the_name_along_only_if_the_copier_may_read_it() {
    let t = a_table().await;
    let source = t.actor("character", true).await;
    let town = t.entry("location", "Harrowmere", false).await;
    let guild = t.entry("faction", "The Quiet Hand", true).await;
    t.set(t.gm, &[source], AffiliationKind::Home, Some(town), None)
        .await
        .unwrap();
    t.set(t.gm, &[source], AffiliationKind::Faction, Some(guild), None)
        .await
        .unwrap();

    let other = a_table().await;
    let stranger = insert_test_user(&mut test_db());
    let mut conn = t.state.pg.acquire().await.unwrap();
    for (by, expected) in [
        (t.gm, vec!["Harrowmere", "The Quiet Hand"]),
        (t.player, vec!["Harrowmere"]),
        (stranger, vec![]),
    ] {
        let copy = other.actor("character", true).await;
        copy_pg(&mut conn, by, source, copy).await.unwrap();
        let mut kept = sqlx::query!(
            "SELECT lore_entry_id, text FROM world_actor_affiliations WHERE actor_id = $1",
            copy
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert!(kept.iter().all(|row| row.lore_entry_id.is_none()));
        kept.sort_by(|a, b| a.text.cmp(&b.text));
        let kept: Vec<_> = kept.into_iter().filter_map(|row| row.text).collect();
        assert_eq!(kept, expected);
    }

    // Within its own world a copy stays linked.
    let twin = t.actor("character", true).await;
    copy_pg(&mut conn, t.gm, source, twin).await.unwrap();
    drop(conn);
    assert_eq!(t.home(t.gm, twin).await.unwrap().lore_entry_id, Some(town));
}

#[tokio::test]
async fn setting_needs_one_connection_and_tells_every_seat_without_naming_the_place() {
    let mut t = a_table().await;
    let actor = t.actor("npc", true).await;
    let vault = t.entry("location", "The Sunken Vault", true).await;
    t.state.pg = pool_of_one();
    t.set(t.gm, &[actor], AffiliationKind::Home, Some(vault), None)
        .await
        .unwrap();

    let told = sqlx::query_scalar!(
        "SELECT token_event FROM world_events WHERE world_id = $1 AND event_code = 26",
        t.world
    )
    .fetch_all(&t.state.pg)
    .await
    .unwrap();
    assert_eq!(told.len(), 1);
    let told = format!("{:?}", told[0]);
    assert!(told.contains(&actor.to_string()));
    assert!(!told.contains("Sunken") && !told.contains(&vault.to_string()));
}
