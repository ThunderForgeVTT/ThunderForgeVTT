//! What `actorsGallery` tells whom (spec 132, contracts/graphql.md).

use super::*;
use crate::test_support::pg::{
    insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member, test_db,
};
use crate::test_support::{pool_of_one, test_app_state};
use serde_json::json;

struct Table {
    state: AppState,
    gm: Uuid,
    world: Uuid,
    scene: Uuid,
    player: Uuid,
    member: Uuid,
}

/// A 5e table with one player.
async fn a_table() -> Table {
    let mut state = test_app_state();
    state.directories.systems_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packs/systems")
        .to_string_lossy()
        .into_owned();
    let mut db = test_db();
    let gm = insert_test_user(&mut db);
    let world = insert_test_world(&mut db, gm);
    let scene = insert_test_scene(&mut db, world, gm);
    let player = insert_test_user(&mut db);
    insert_test_world_member(&mut db, world, player, "Player");
    let member = sqlx::query_scalar!(
        "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
        world,
        player
    )
    .fetch_one(&state.pg)
    .await
    .unwrap();
    let table = Table {
        state,
        gm,
        world,
        scene,
        player,
        member,
    };
    table.plays("dnd5e").await;
    table
}

impl Table {
    async fn plays(&self, system: &str) {
        sqlx::query!(
            "UPDATE worlds SET game_system_id = $2 WHERE id = $1",
            self.world,
            system
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    async fn actor(&self, actor_type: &str, label: &str, visible: bool, offered: bool) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query!(
            "INSERT INTO world_actors
                 (origin, id, world_id, scene_id, actor_type, game_system_id, label,
                  created_by, owned_by, is_public, is_npc, available_for_claim,
                  visible_to_players, created_at, updated_at)
             VALUES ('Authored', $1, $2, $3, $4, 'dnd5e', $5, $6, $6, false, $7, $8, $9, $10, $10)",
            id,
            self.world,
            self.scene,
            actor_type,
            label,
            self.gm,
            actor_type == "npc",
            offered,
            visible,
            chrono::Utc::now().naive_utc() - chrono::Duration::days(1),
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        id
    }

    async fn sheet(&self, actor: Uuid, traits: Value) {
        sqlx::query!(
            "INSERT INTO world_actor_system_data
                 (actor_id, game_system_id, trait_data, created_by, updated_by)
             VALUES ($1, 'dnd5e', $2, $3, $3)",
            actor,
            traits,
            self.gm
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }

    async fn claim(&self, actor: Uuid) {
        crate::graphql::mutations_actor_claims::claim_actor_impl(
            &self.state,
            self.player,
            self.world,
            actor,
        )
        .await
        .expect("the player takes the character");
    }

    async fn read(&self, user: Uuid) -> ActorsGallery {
        actors_gallery_impl(&self.state, Viewer::caller(user, false), self.world)
            .await
            .expect("a member reads the gallery")
    }

    async fn card(&self, user: Uuid, actor: Uuid) -> Option<GalleryActor> {
        self.read(user)
            .await
            .actors
            .into_iter()
            .find(|card| card.actor_id == actor)
    }
}

#[tokio::test]
async fn a_card_carries_what_the_sheet_says_in_the_systems_words() {
    let t = a_table().await;
    let aria = t.actor("character", "Aria", true, true).await;
    t.sheet(
        aria,
        json!({ "level": 5, "race": " Elf ", "classes": [
            { "name": "Wizard", "level": 3 }, { "name": "Cleric", "level": 2 }] }),
    )
    .await;
    let ogre = t.actor("npc", "Ogre", true, false).await;
    t.sheet(ogre, json!({ "creature_type": "Giant", "level": "?" }))
        .await;

    let gallery = t.read(t.gm).await;
    assert_eq!(
        gallery.fields.iter().map(|f| f.key).collect::<Vec<_>>(),
        [
            ActorSummaryKey::Level,
            ActorSummaryKey::Class,
            ActorSummaryKey::Race,
            ActorSummaryKey::Type
        ]
    );
    assert_eq!(gallery.fields[3].label, "Creature type");

    let aria = t.card(t.gm, aria).await.unwrap();
    assert_eq!(aria.level, Some(5));
    assert_eq!(aria.classes, ["Wizard", "Cleric"]);
    assert_eq!(aria.race.as_deref(), Some("Elf"));
    assert_eq!(aria.creature_type, None);
    assert!(
        aria.changed_at > Utc::now() - chrono::Duration::hours(1),
        "a sheet written today changed the actor today"
    );

    let ogre = t.card(t.gm, ogre).await.unwrap();
    assert_eq!(ogre.creature_type.as_deref(), Some("Giant"));
    assert_eq!(ogre.level, None);
}

#[tokio::test]
async fn a_system_that_says_nothing_offers_no_facts() {
    let t = a_table().await;
    let aria = t.actor("character", "Aria", true, true).await;
    t.sheet(aria, json!({ "level": 5 })).await;
    t.plays("no-such-system").await;

    let gallery = t.read(t.gm).await;
    assert!(gallery.fields.is_empty());
    assert_eq!(gallery.actors[0].level, None);
}

#[tokio::test]
async fn an_assigned_character_names_its_player_and_is_not_offered() {
    let t = a_table().await;
    let aria = t.actor("character", "Aria", true, true).await;
    let spare = t.actor("character", "Spare", true, false).await;

    let before = t.card(t.gm, aria).await.unwrap();
    assert!(before.offered && before.player.is_none());
    assert!(!t.card(t.gm, spare).await.unwrap().offered);

    t.claim(aria).await;
    let after = t.card(t.gm, aria).await.unwrap();
    let player = after.player.expect("the player's name");
    assert_eq!((player.member_id, player.user_id), (t.member, t.player));
    assert!(!player.username.is_empty());
    assert!(!after.offered);
}

/// 🔐 SECURITY: a hidden NPC is not there at all for a player.
#[tokio::test]
async fn a_player_never_sees_a_hidden_npc_or_who_is_hidden() {
    let t = a_table().await;
    let hidden = t.actor("npc", "The Traitor", false, false).await;
    let met = t.actor("npc", "Innkeeper", true, false).await;

    assert_eq!(t.card(t.player, hidden).await, None);
    let met_card = t.card(t.player, met).await.unwrap();
    assert_eq!(met_card.visible_to_players, None);
    assert!(!met_card.may_edit && !met_card.may_change_imagery);

    let gms = t.card(t.gm, hidden).await.unwrap();
    assert_eq!(gms.visible_to_players, Some(false));
    assert!(gms.may_edit && gms.may_change_imagery);
}

/// The Game Master seeing the world as a player gets the player's answer.
#[tokio::test]
async fn viewing_as_a_player_hides_what_the_player_cannot_see() {
    let t = a_table().await;
    let hidden = t.actor("npc", "The Traitor", false, false).await;
    let viewer = Viewer {
        user_id: t.player,
        is_admin: false,
        viewing_as: true,
        as_character: None,
    };
    let gallery = actors_gallery_impl(&t.state, viewer, t.world)
        .await
        .unwrap();
    assert!(gallery.actors.iter().all(|a| a.actor_id != hidden));
}

#[tokio::test]
async fn a_stranger_is_refused() {
    let t = a_table().await;
    t.actor("character", "Aria", true, true).await;
    let stranger = insert_test_user(&mut test_db());
    let answer = actors_gallery_impl(&t.state, Viewer::caller(stranger, false), t.world).await;
    assert!(answer.is_err());
}

/// 🔐 SECURITY: content a moderator disabled is gone here too.
#[tokio::test]
async fn a_disabled_actor_is_left_out() {
    let t = a_table().await;
    let taken_down = t.actor("character", "Copied", true, true).await;
    let kept = t.actor("character", "Aria", true, true).await;
    sqlx::query!(
        "INSERT INTO content_moderation_actions
             (case_id, action_type, entity_type, entity_id, world_id,
              claimant_name, claimant_contact, copyrighted_work_description,
              infringing_material_location, good_faith_statement, accuracy_statement,
              signature, validity_result)
         VALUES ($1, 'content_disabled', 'world_actor', $2, $3, 'Acme Corp',
                 'legal@acme.example', 'Acme Sourcebook', 'here', true, true, 'Jane', 'valid')",
        Uuid::now_v7(),
        taken_down,
        t.world
    )
    .execute(&t.state.pg)
    .await
    .unwrap();

    let ids: Vec<Uuid> = t
        .read(t.gm)
        .await
        .actors
        .iter()
        .map(|a| a.actor_id)
        .collect();
    assert_eq!(ids, [kept]);
}

/// The rows here and the per-actor rules must not drift apart.
#[tokio::test]
async fn permissions_agree_with_the_per_actor_rules() {
    let t = a_table().await;
    let claimed = t.actor("character", "Claimed", true, true).await;
    let by_hand = t.actor("character", "By hand", true, true).await;
    let locked = t.actor("npc", "Untouched", true, false).await;
    t.claim(claimed).await;
    sqlx::query!(
        "INSERT INTO world_actor_permissions (id, actor_id, user_id, level)
         VALUES (gen_random_uuid(), $1, $2, 'Editor')",
        by_hand,
        t.player
    )
    .execute(&t.state.pg)
    .await
    .unwrap();

    for allowed in [true, false] {
        sqlx::query!(
            "UPDATE worlds SET allow_player_actor_art = $2 WHERE id = $1",
            t.world,
            allowed
        )
        .execute(&t.state.pg)
        .await
        .unwrap();
        for actor in [claimed, by_hand, locked] {
            for user in [t.gm, t.player] {
                let card = t.card(user, actor).await.unwrap();
                let level = crate::auth::actor_permissions::effective_actor_permission(
                    &t.state, user, false, actor,
                )
                .await
                .unwrap();
                assert_eq!(
                    card.may_edit,
                    level.rank() >= ActorPermissionLevel::Editor.rank()
                );
                let art = crate::auth::actor_imagery::may_change_actor_imagery(
                    &t.state, user, false, actor,
                )
                .await
                .unwrap();
                assert_eq!(
                    card.may_change_imagery,
                    art.is_ok(),
                    "{} allowed={allowed}",
                    card.label
                );
            }
        }
    }
}

/// One connection at a time, however many actors there are.
#[tokio::test]
async fn a_full_world_is_read_on_one_connection() {
    let mut t = a_table().await;
    for n in 0..60 {
        t.actor("npc", &format!("Guard {n}"), true, false).await;
    }
    t.state.pg = pool_of_one();
    assert_eq!(t.read(t.player).await.actors.len(), 60);
}

/// Spec 132: a home in lore a player may not read is as if none were set.
#[tokio::test]
async fn a_card_names_a_home_only_to_those_who_may_read_it() {
    let t = a_table().await;
    let actor = t.actor("npc", "The Reeve", true, false).await;
    let entry = crate::test_support::pg::insert_test_lore_entry(&mut test_db(), t.world, t.gm);
    sqlx::query!(
        "UPDATE world_lore_entries SET kind = 'location', title = 'Harrowmere', hidden = true
         WHERE id = $1",
        entry
    )
    .execute(&t.state.pg)
    .await
    .unwrap();
    sqlx::query!(
        "INSERT INTO world_actor_affiliations (actor_id, kind, lore_entry_id, text)
         VALUES ($1, 'home', $2, NULL), ($1, 'faction', NULL, 'The Watch')",
        actor,
        entry
    )
    .execute(&t.state.pg)
    .await
    .unwrap();

    let card = t.card(t.gm, actor).await.unwrap();
    assert_eq!(card.home_town.unwrap().text, "Harrowmere");
    let card = t.card(t.player, actor).await.unwrap();
    assert_eq!(card.home_town, None);
    assert_eq!(card.faction.unwrap().text, "The Watch");
}
