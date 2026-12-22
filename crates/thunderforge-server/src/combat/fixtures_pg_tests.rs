//! The fight's table, built on a [`TestDb`] as `test_support::pg` builds the
//! shared fixtures. Synchronous, so they work in a `#[test]` and a
//! `#[tokio::test]` alike: each call runs on a connection of its own.

use serde_json::json;
use uuid::Uuid;

use crate::combat::attack::{AttackRequest, MadeAttack};
use crate::combat::records::{AttackRecord, OfferRecord};
use crate::compendium::origin::ContentOrigin;
use crate::test_support::pg::{
    TestDb, insert_test_scene, insert_test_user, insert_test_world, insert_test_world_member,
};

pub use super::{
    ARIA_AC, ARIA_HP, FightTable, GOBLIN_AC, GOBLIN_HP, OGRE_AC, OGRE_HP, OGRE_NAME, SYSTEMS_DIR,
    rng,
};

/// The party has met these two. Owner decision 2026-09-15 makes every NPC
/// hidden until its Game Master shows it, and a hidden NPC's tokens are
/// nameless to players whatever their own switch says — so a test about what
/// the *board* shows says so here, and leaves sight the only variable. A test
/// about NPC visibility itself takes the table as it comes.
pub fn show_npcs(db: &mut TestDb, t: &FightTable) {
    let ids = [t.goblin_actor, t.ogre_actor];
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_actors SET visible_to_players = true WHERE id = ANY($1)",
                &ids[..],
            )
            .execute(c)
            .await
            .expect("show the NPCs");
        })
    })
}

fn actor(
    db: &mut TestDb,
    t: (Uuid, Uuid, Uuid),
    label: &str,
    is_npc: bool,
    hp: i32,
    ac: i32,
) -> Uuid {
    let (world_id, scene_id, gm) = t;
    let label = label.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type,
                     game_system_id, label, created_by, owned_by, is_public, is_npc,
                     created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, 'dnd5e', $6, $7, $7, false, $8, $9, $9)",
                ContentOrigin::Authored as ContentOrigin,
                id,
                world_id,
                scene_id,
                if is_npc { "npc" } else { "character" },
                label,
                gm,
                is_npc,
                now,
            )
            .execute(&mut *c)
            .await
            .expect("insert actor");
            sqlx::query!(
                "INSERT INTO world_actor_system_data (actor_id, game_system_id, resource_data,
                     ability_data, created_by, updated_by)
                 VALUES ($1, 'dnd5e', $2, $3, $4, $4)",
                id,
                json!({ "current_hp": hp, "max_hp": hp, "temporary_hp": 0 }),
                json!({
                    "strength": 14, "dexterity": 12, "constitution": 12,
                    "intelligence": 10, "wisdom": 10, "charisma": 10,
                    "armor_class": ac
                }),
                gm,
            )
            .execute(&mut *c)
            .await
            .expect("insert sheet");
            id
        })
    })
}

#[allow(clippy::too_many_arguments)]
pub fn place(
    db: &mut TestDb,
    scene_id: Uuid,
    actor_id: Option<Uuid>,
    owner: Option<Uuid>,
    linked: bool,
    system_data: Option<serde_json::Value>,
    label: &str,
    at: (f64, f64),
) -> Uuid {
    let label = label.to_owned();
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO tokens (token_id, scene_id, actor_id, owner_user_id, linked,
                     system_data, metadata, x, y, rotation, scale, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0.0, 1.0, $10, $10)",
                id,
                scene_id,
                actor_id,
                owner,
                linked,
                system_data,
                json!({ "label": label }),
                at.0,
                at.1,
                now,
            )
            .execute(c)
            .await
            .expect("insert token");
            id
        })
    })
}

pub fn ability(
    db: &mut TestDb,
    world_id: Uuid,
    gm: Uuid,
    name: &str,
    to_hit: &str,
    damage: &str,
) -> Uuid {
    let (name, to_hit, damage) = (name.to_owned(), to_hit.to_owned(), damage.to_owned());
    db.run(move |c| {
        Box::pin(async move {
            let id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO world_abilities (origin, id, world_id, name, classification,
                     created_by, updated_by)
                 VALUES ($1, $2, $3, $4, 'feat', $5, $5)",
                ContentOrigin::Authored as ContentOrigin,
                id,
                world_id,
                name,
                gm,
            )
            .execute(&mut *c)
            .await
            .expect("insert ability");
            for (order, (kind, formula)) in [("attack_roll", to_hit), ("damage", damage)]
                .into_iter()
                .enumerate()
            {
                sqlx::query!(
                    "INSERT INTO world_ability_effects (id, ability_id, effect_type, formula,
                         target, sort_order)
                     VALUES ($1, $2, $3, $4, 'one creature', $5)",
                    Uuid::now_v7(),
                    id,
                    kind,
                    formula,
                    order as i32,
                )
                .execute(&mut *c)
                .await
                .expect("insert effect");
            }
            id
        })
    })
}

pub fn attach(db: &mut TestDb, actor_id: Uuid, ability_id: Uuid) {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO world_actor_abilities (id, actor_id, ability_id, ability_name_snapshot)
                 VALUES ($1, $2, $3, 'x')",
                Uuid::now_v7(),
                actor_id,
                ability_id,
            )
            .execute(c)
            .await
            .expect("attach ability");
        })
    })
}

/// Aria at the origin, the goblin two squares east, the ogre four east. No
/// walls, daylight: everybody sees everybody until a test says otherwise.
pub fn table(db: &mut TestDb) -> FightTable {
    let gm = insert_test_user(db);
    let player = insert_test_user(db);
    let stranger = insert_test_user(db);
    let world_id = insert_test_world(db, gm);
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE worlds SET game_system_id = 'dnd5e' WHERE id = $1",
                world_id
            )
            .execute(c)
            .await
            .expect("set system");
        })
    });
    insert_test_world_member(db, world_id, player, "Player");
    insert_test_world_member(db, world_id, stranger, "Player");
    let scene_id = insert_test_scene(db, world_id, gm);
    let t = (world_id, scene_id, gm);

    let aria_actor = actor(db, t, "Aria", false, ARIA_HP, ARIA_AC);
    let goblin_actor = actor(db, t, "Goblin", true, GOBLIN_HP, GOBLIN_AC);
    let ogre_actor = actor(db, t, OGRE_NAME, true, OGRE_HP, OGRE_AC);

    let aria = place(
        db,
        scene_id,
        Some(aria_actor),
        Some(player),
        true,
        None,
        "Aria",
        (0.0, 0.0),
    );
    let goblin = place(
        db,
        scene_id,
        Some(goblin_actor),
        Some(gm),
        false,
        Some(json!({ "current_hp": GOBLIN_HP, "max_hp": GOBLIN_HP, "temporary_hp": 0 })),
        "Goblin",
        (100.0, 0.0),
    );
    let ogre = place(
        db,
        scene_id,
        Some(ogre_actor),
        Some(gm),
        true,
        None,
        OGRE_NAME,
        (200.0, 0.0),
    );

    let longsword = ability(db, world_id, gm, "Longsword", "1d20+100", "5");
    let whiff = ability(db, world_id, gm, "Whiff", "1d20-100", "5");
    let greatclub = ability(db, world_id, gm, "Greatclub", "1d20+100", "9");
    attach(db, aria_actor, longsword);
    attach(db, aria_actor, whiff);
    attach(db, ogre_actor, greatclub);

    FightTable {
        world_id,
        scene_id,
        gm,
        player,
        stranger,
        aria_actor,
        aria,
        goblin_actor,
        goblin,
        ogre_actor,
        ogre,
        longsword,
        whiff,
        greatclub,
    }
}

/// A running fight in the scene with the given combatants, on `active`'s turn.
pub fn fight(db: &mut TestDb, t: &FightTable, combatants: &[(Uuid, &str)], active: Uuid) -> Uuid {
    let (world_id, scene_id, gm) = (t.world_id, t.scene_id, t.gm);
    let combatants: Vec<(Uuid, String)> = combatants
        .iter()
        .map(|(token, label)| (*token, (*label).to_owned()))
        .collect();
    db.run(move |c| {
        Box::pin(async move {
            let combat_id = Uuid::now_v7();
            sqlx::query!(
                "INSERT INTO world_combats (id, world_id, scene_id, created_by)
                 VALUES ($1, $2, $3, $4)",
                combat_id,
                world_id,
                Some(scene_id),
                gm,
            )
            .execute(&mut *c)
            .await
            .expect("start combat");
            let mut active_id = None;
            for (index, (token, label)) in combatants.into_iter().enumerate() {
                let id = Uuid::now_v7();
                sqlx::query!(
                    "INSERT INTO world_combatants (id, combat_id, actor_id, token_id, label,
                         initiative, tiebreak, is_npc)
                     VALUES ($1, $2, NULL, $3, $4, $5, 0, false)",
                    id,
                    combat_id,
                    token,
                    label,
                    20 - index as i32,
                )
                .execute(&mut *c)
                .await
                .expect("add combatant");
                if token == active {
                    active_id = Some(id);
                }
            }
            sqlx::query!(
                "UPDATE world_combats SET active_combatant_id = $2 WHERE id = $1",
                combat_id,
                active_id,
            )
            .execute(&mut *c)
            .await
            .expect("set turn");
            combat_id
        })
    })
}

/// `user` attacks through the sqlx path (`make_attack_pg`).
pub fn attack(
    db: &mut TestDb,
    user: Uuid,
    attacker: Uuid,
    ability: Uuid,
    target: Option<Uuid>,
) -> Result<MadeAttack, crate::combat::attack::FightRefusal> {
    db.run(move |c| {
        Box::pin(async move {
            crate::combat::attack::make_attack_pg(
                c,
                SYSTEMS_DIR,
                user,
                false,
                &AttackRequest {
                    attacker: crate::combat::attack::Attacker::Token(attacker),
                    ability_id: Some(ability),
                    target_token_id: target,
                    ..Default::default()
                },
                &mut rng(),
            )
            .await
        })
    })
}

pub fn attack_row(db: &mut TestDb, id: Uuid) -> AttackRecord {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_as!(
                AttackRecord,
                r#"SELECT id, world_id, scene_id, combat_id, attacker_token_id, target_token_id,
                       attacker_label, target_label, ability_id, item_id, ability_name,
                       multiattack_of, to_hit_roll_id, damage_roll_id, defence, outcome,
                       distance, flags AS "flags: Vec<Option<String>>", action_cost, created_by,
                       updated_by, created_at, updated_at, attacker_kind, reroll_of
                   FROM world_attacks WHERE id = $1"#,
                id,
            )
            .fetch_one(c)
            .await
            .expect("attack row")
        })
    })
}

pub fn offer_row(db: &mut TestDb, id: Uuid) -> OfferRecord {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_as!(
                OfferRecord,
                "SELECT id, world_id, scene_id, attack_id, target_token_id, target_linked, kind,
                     amount, status, resolved_by, resolved_on_behalf, resolved_at, created_by,
                     updated_by, created_at, updated_at, rolled_amount, parts, save_id,
                     effect_id, condition_id, level
                 FROM world_offers WHERE id = $1",
                id,
            )
            .fetch_one(c)
            .await
            .expect("offer row")
        })
    })
}

pub fn attacks_in(db: &mut TestDb, scene_id: Uuid) -> i64 {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "n!" FROM world_attacks WHERE scene_id = $1"#,
                scene_id
            )
            .fetch_one(c)
            .await
            .expect("count attacks")
        })
    })
}

pub fn offers_in(db: &mut TestDb, world_id: Uuid) -> i64 {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                r#"SELECT COUNT(*) AS "n!" FROM world_offers WHERE world_id = $1"#,
                world_id
            )
            .fetch_one(c)
            .await
            .expect("count offers")
        })
    })
}

/// A copy's current hit points.
pub fn copy_hp(db: &mut TestDb, token: Uuid) -> i64 {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!("SELECT system_data FROM tokens WHERE token_id = $1", token)
                .fetch_one(c)
                .await
                .expect("token")
                .and_then(|d| d.get("current_hp").and_then(|v| v.as_i64()))
                .expect("current_hp")
        })
    })
}

/// An actor's current hit points.
pub fn actor_hp(db: &mut TestDb, actor: Uuid) -> i64 {
    db.run(move |c| {
        Box::pin(async move {
            sqlx::query_scalar!(
                "SELECT resource_data FROM world_actor_system_data WHERE actor_id = $1",
                actor
            )
            .fetch_one(c)
            .await
            .expect("sheet")
            .and_then(|d| d.get("current_hp").and_then(|v| v.as_i64()))
            .expect("current_hp")
        })
    })
}

/// A vision-blocking wall from (x1, y1) to (x2, y2).
pub fn wall(db: &mut TestDb, t: &FightTable, from: (f64, f64), to: (f64, f64)) {
    let (scene_id, gm) = (t.scene_id, t.gm);
    db.run(move |c| {
        Box::pin(async move {
            let now = chrono::Utc::now().naive_utc();
            sqlx::query!(
                "INSERT INTO walls (wall_id, scene_id, x1, y1, x2, y2, blocks_vision,
                     blocks_movement, created_by, updated_by, created_at, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, true, true, $7, $7, $8, $8)",
                Uuid::now_v7(),
                scene_id,
                from.0,
                from.1,
                to.0,
                to.1,
                gm,
                now,
            )
            .execute(c)
            .await
            .expect("insert wall");
        })
    })
}

pub fn pause(db: &mut TestDb, t: &FightTable) {
    let (gm, world_id) = (t.gm, t.world_id);
    db.run(move |c| {
        Box::pin(async move {
            crate::play_pause::pause_world_pg(
                c,
                gm,
                world_id,
                "Stopping play.",
                crate::play_pause::TriggerDetail::operator(),
            )
            .await
            .expect("paused");
        })
    })
}
