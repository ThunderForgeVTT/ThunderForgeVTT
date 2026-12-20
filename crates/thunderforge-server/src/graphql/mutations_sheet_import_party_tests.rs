//! Spec 122: two characters in one world brought in from sheets that print
//! the same rules with their own numbers (the invented barbarian twins).
//! The world keeps one piece per rule; each character rolls and reads its
//! own numbers; a re-import corrects a link that held another's.

use super::*;
use crate::combat::weapon::{find_weapon_pg, parts_of_pg};
use thunderforge_sheet_import::Resolution;

const ONE: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/barbarian12.pdf");
const TWIN: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/barbarian12-twin.pdf");

impl Table {
    /// A second character in the same world, on the same scene.
    fn second(&self) -> Table {
        let first = self.actor;
        let scene = db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!("SELECT scene_id FROM world_actors WHERE id = $1", first)
                    .fetch_one(c)
                    .await
            })
        })
        .expect("the first actor's scene");
        let mut db = test_db();
        let actor = insert_test_actor(&mut db, self.world, scene, self.gm);
        Table {
            state: self.state.clone(),
            gm: self.gm,
            world: self.world,
            actor,
        }
    }

    /// The Game Master brings `bytes` onto this actor, as reviewed.
    async fn import(&self, bytes: &[u8]) {
        let plan = self.plan_of(self.gm, bytes, None).await.expect("a plan");
        self.apply(self.gm, bytes, None, plan_hash(&plan))
            .await
            .expect("applied");
    }

    /// The staged piece of that kind and name, newest first.
    fn staged(&self, kind: &str, name: &str) -> Vec<Uuid> {
        let (world, kind, name) = (self.world, kind.to_string(), name.to_string());
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT id FROM world_staged_content
                     WHERE world_id = $1 AND kind = $2 AND name = $3
                     ORDER BY created_at DESC",
                    world,
                    kind,
                    name,
                )
                .fetch_all(c)
                .await
            })
        })
        .unwrap()
    }

    async fn adopt(&self, staged: Uuid) -> Uuid {
        let mut conn = self.state.pg.acquire().await.unwrap();
        let piece = crate::staged_content::decide::adopt(&mut conn, self.gm, staged)
            .await
            .expect("the GM adopts it");
        piece.adopted_ability_id.expect("an ability")
    }

    /// What this actor's attack with `ability` rolls: to-hit, then damage.
    async fn rolls(&self, ability: Uuid) -> (String, Vec<String>) {
        let mut conn = self.state.pg.acquire().await.unwrap();
        let weapon = find_weapon_pg(
            &mut conn,
            self.world,
            Some(self.actor),
            true,
            Some(ability),
            None,
        )
        .await
        .unwrap_or_else(|e| panic!("{}", e.message()));
        let parts = parts_of_pg(&mut conn, self.world, Some(self.actor), &weapon)
            .await
            .unwrap_or_else(|e| panic!("{}", e.message()));
        (parts[0].to_hit.clone(), parts[0].damage.clone())
    }

    /// This actor's link to a piece: its details and how many links it has.
    fn link_to(&self, piece: Uuid) -> (Option<String>, i64) {
        let actor = self.actor;
        db_sync(move |c| {
            Box::pin(async move {
                let rows = sqlx::query!(
                    "SELECT details FROM world_actor_abilities
                     WHERE actor_id = $1 AND (ability_id = $2 OR staged_id = $2)",
                    actor,
                    piece,
                )
                .fetch_all(c)
                .await?;
                Ok::<_, sqlx::Error>((
                    rows.first().and_then(|r| r.details.clone()),
                    rows.len() as i64,
                ))
            })
        })
        .unwrap()
    }
}

/// User Story 1, acceptance 1 and 4 (FR-010, FR-013).
#[tokio::test]
async fn each_character_rolls_its_own_unarmed_strike() {
    let one = table();
    let twin = one.second();
    one.import(ONE).await;
    let staged = one.staged("feature", "Unarmed Strike");
    assert_eq!(staged.len(), 1, "one piece staged");
    let unarmed = one.adopt(staged[0]).await;

    let plan = twin.plan_of(twin.gm, TWIN, None).await.expect("a plan");
    let row = plan
        .content
        .iter()
        .find(|c| c.name == "Unarmed Strike")
        .expect("planned");
    assert_eq!(
        row.resolution,
        Resolution::World {
            id: unarmed.to_string()
        }
    );
    twin.import(TWIN).await;

    assert_eq!(
        one.rolls(unarmed).await,
        ("1d20+8".into(), vec!["5".into()])
    );
    assert_eq!(
        twin.rolls(unarmed).await,
        ("1d20+9".into(), vec!["6".into()])
    );
    // Without an actor, the world's own formulas: the first importer's.
    let mut conn = one.state.pg.acquire().await.unwrap();
    let weapon = find_weapon_pg(&mut conn, one.world, None, true, Some(unarmed), None)
        .await
        .unwrap_or_else(|e| panic!("{}", e.message()));
    let parts = parts_of_pg(&mut conn, one.world, None, &weapon)
        .await
        .unwrap_or_else(|e| panic!("{}", e.message()));
    assert_eq!(parts[0].to_hit, "1d20+8");
    // The sheet's surfaces see the same: the link's effects.
    let entries = crate::graphql::mutations_actor_abilities::actor_abilities_impl(
        &twin.state,
        twin.gm,
        false,
        twin.actor,
    )
    .await
    .expect("the twin's abilities");
    let entry = entries
        .iter()
        .find(|e| e.ability_id == Some(unarmed))
        .expect("linked");
    assert_eq!(entry.attack_effects[0].effect_type, "ATTACK_ROLL");
    assert_eq!(entry.attack_effects[0].formula, "1d20+9");
}

/// User Story 2 (FR-011, FR-020, FR-021, FR-040).
#[tokio::test]
async fn one_rule_is_one_piece_and_each_keeps_its_own_text() {
    let one = table();
    let twin = one.second();
    one.import(ONE).await;
    let plan = twin.plan_of(twin.gm, TWIN, None).await.expect("a plan");
    for name in ["Unarmored Defense", "Relentless Rage", "Unarmed Strike"] {
        let row = plan
            .content
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("{name} planned"));
        assert!(
            matches!(row.resolution, Resolution::StagedExisting { .. }),
            "{name}: {:?}",
            row.resolution
        );
    }
    twin.import(TWIN).await;
    let defense = one.staged("feature", "Unarmored Defense");
    assert_eq!(defense.len(), 1, "one Unarmored Defense for the GM");
    let (mine, _) = one.link_to(defense[0]);
    let (theirs, count) = twin.link_to(defense[0]);
    assert!(
        mine.as_deref().is_some_and(|t| t.contains("16")),
        "{mine:?}"
    );
    assert!(
        theirs.as_deref().is_some_and(|t| t.contains("17")),
        "{theirs:?}"
    );
    assert_eq!(count, 1);
    // A generic species trait is the species' own.
    assert_eq!(one.staged("species_trait", "Stonekin Speed").len(), 1);
    assert_eq!(one.staged("species_trait", "Cinderborn Speed").len(), 1);
    assert!(one.staged("species_trait", "Speed").is_empty());
}

/// FR-014, User Story 1 acceptance 3: a character whose link holds none of
/// its own numbers (as every import before spec 122 left it) rolls the
/// shared entry's; imported again, it rolls its own, with no new link and
/// nothing staged again.
#[tokio::test]
async fn a_reimport_corrects_a_link_that_held_another_s_numbers() {
    let one = table();
    let twin = one.second();
    one.import(ONE).await;
    let unarmed = one.adopt(one.staged("feature", "Unarmed Strike")[0]).await;
    twin.import(TWIN).await;
    let actor = twin.actor;
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "UPDATE world_actor_abilities SET attack = NULL, details = NULL
                 WHERE actor_id = $1",
                actor,
            )
            .execute(c)
            .await
        })
    })
    .unwrap();
    assert_eq!(twin.rolls(unarmed).await.0, "1d20+8", "the shared numbers");
    let staged_before = db_sync({
        let world = one.world;
        move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    r#"SELECT COUNT(*) AS "n!" FROM world_staged_content WHERE world_id = $1"#,
                    world,
                )
                .fetch_one(c)
                .await
            })
        }
    })
    .unwrap();

    twin.import(TWIN).await;
    assert_eq!(
        twin.rolls(unarmed).await,
        ("1d20+9".into(), vec!["6".into()])
    );
    assert_eq!(twin.link_to(unarmed).1, 1, "one link, not two");
    let staged_after = db_sync({
        let world = one.world;
        move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    r#"SELECT COUNT(*) AS "n!" FROM world_staged_content WHERE world_id = $1"#,
                    world,
                )
                .fetch_one(c)
                .await
            })
        }
    })
    .unwrap();
    assert_eq!(staged_before, staged_after, "nothing staged again");
}

/// Spec 122 FR-014, for content already adopted: before spec 122 two
/// characters printing one rule with their own numbers made two world
/// entries of one name. A re-import resolves the rule to the world's oldest
/// entry of that name and moves the link there, with the character's own
/// text on it, so the newer duplicate is left with no character holding it
/// and the Game Master may delete it. Nothing is staged.
#[tokio::test]
async fn a_reimport_folds_a_character_onto_the_older_of_two_world_entries() {
    let one = table();
    let twin = one.second();
    one.import(ONE).await;
    let older = one
        .adopt(one.staged("feature", "Unarmored Defense")[0])
        .await;
    twin.import(TWIN).await;
    // The duplicate as an import before spec 122 left it: a newer world
    // entry of the same name, holding the twin's link.
    let actor = twin.actor;
    let newer = db_sync(move |c| {
        Box::pin(async move {
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO world_abilities (origin, world_id, name, description,
                     classification, gm_only, created_by, updated_by, created_at, updated_at)
                 SELECT origin, world_id, name, description, classification, gm_only,
                     created_by, updated_by, created_at + interval '1 second',
                     updated_at + interval '1 second'
                 FROM world_abilities WHERE id = $1
                 RETURNING id",
            )
            .bind(older)
            .fetch_one(&mut *c)
            .await?;
            sqlx::query(
                "UPDATE world_actor_abilities SET ability_id = $1, staged_id = NULL,
                     details = NULL, attack = NULL
                 WHERE actor_id = $2 AND ability_name_snapshot = 'Unarmored Defense'",
            )
            .bind(id)
            .bind(actor)
            .execute(&mut *c)
            .await?;
            Ok::<_, sqlx::Error>(id)
        })
    })
    .unwrap();
    assert_eq!(twin.link_to(newer).1, 1);
    let staged_before = one.staged("feature", "Unarmored Defense").len();

    twin.import(TWIN).await;
    let (text, count) = twin.link_to(older);
    assert_eq!(count, 1, "the twin's link is on the older entry");
    assert!(
        text.as_deref().is_some_and(|t| t.contains("17")),
        "{text:?}"
    );
    assert_eq!(twin.link_to(newer).1, 0, "nobody holds the duplicate");
    assert_eq!(
        one.staged("feature", "Unarmored Defense").len(),
        staged_before,
        "nothing staged"
    );
}
