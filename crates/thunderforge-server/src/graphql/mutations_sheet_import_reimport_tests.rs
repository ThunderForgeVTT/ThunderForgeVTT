//! Spec 048 T071 (User Story 5): a character comes back changed. The same
//! invented fighter-wizard at level 5 and then at level 6, brought onto the
//! actor that holds the first import.

use super::*;
use thunderforge_sheet_import::{ImportPlan, PlanCertainty, Resolution};

const LEVEL_SIX: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/fighter3-wizard2-l6.pdf");

impl Table {
    async fn bring(
        &self,
        user: Uuid,
        bytes: &[u8],
        overwrite: &[&str],
    ) -> crate::sheet_import::ActorImport {
        let plan = self.plan_of(user, bytes, None).await.expect("a plan");
        apply_sheet_import_impl(
            &self.state,
            &systems_dir(),
            user,
            false,
            ApplyInput {
                actor_id: self.actor,
                bytes: bytes.to_vec(),
                corrections: None,
                overwrite_play_state: overwrite.iter().map(|t| t.to_string()).collect(),
                plan_hash: plan_hash(&plan),
                clear_description: false,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("applied: {} {e:?}", e.code()))
    }

    /// The table plays: the character takes damage and spends a slot.
    fn play(&self) {
        let actor = self.actor;
        db_sync(move |c| {
            Box::pin(async move {
                let row = sqlx::query!(
                    "SELECT resource_data, spell_data FROM world_actor_system_data
                     WHERE actor_id = $1 LIMIT 1",
                    actor,
                )
                .fetch_one(&mut *c)
                .await?;
                let mut resources = row.resource_data.unwrap_or_else(|| json!({}));
                resources["current_hp"] = json!(7);
                resources["death_save_failures"] = json!(1);
                let mut spells = row.spell_data.unwrap_or_else(|| json!({}));
                spells["spell_slots_used"] = json!({ "level_1": 2 });
                sqlx::query!(
                    "UPDATE world_actor_system_data SET resource_data = $2, spell_data = $3
                     WHERE actor_id = $1",
                    actor,
                    resources,
                    spells,
                )
                .execute(&mut *c)
                .await
            })
        })
        .expect("play written");
    }

    fn resource(&self, key: &str) -> Value {
        let actor = self.actor;
        let (resources, spells) = db_sync(move |c| {
            Box::pin(async move {
                sqlx::query!(
                    "SELECT resource_data, spell_data FROM world_actor_system_data
                     WHERE actor_id = $1 LIMIT 1",
                    actor,
                )
                .fetch_optional(c)
                .await
                .map(|row| {
                    row.map(|r| (r.resource_data, r.spell_data))
                        .unwrap_or_default()
                })
            })
        })
        .unwrap();
        let resources = resources.unwrap_or_default();
        let spells = spells.unwrap_or_default();
        resources
            .get(key)
            .or_else(|| spells.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn ability_links(&self) -> Vec<String> {
        let actor = self.actor;
        let mut names = db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT ability_name_snapshot FROM world_actor_abilities WHERE actor_id = $1",
                    actor,
                )
                .fetch_all(c)
                .await
            })
        })
        .unwrap();
        names.sort();
        names
    }

    /// The staged spell of that name (a Shield is also a fighter's item).
    fn staged_spell(&self, name: &str) -> Uuid {
        let (world, name) = (self.world, name.to_string());
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar!(
                    "SELECT id FROM world_staged_content
                     WHERE world_id = $1 AND name = $2 AND kind <> 'item'
                     LIMIT 1",
                    world,
                    name,
                )
                .fetch_one(c)
                .await
                .map_err(|e| format!("{name} is staged: {e}"))
            })
        })
        .unwrap_or_else(|e| panic!("{e}"))
    }
}

fn changed(plan: &ImportPlan) -> Vec<&str> {
    plan.fields.iter().map(|f| f.path.as_str()).collect()
}

#[tokio::test]
async fn a_reimport_changes_only_what_differs_into_the_next_version() {
    let t = table();
    let player = t.claimant().await;
    let first = t.bring(player, FIGHTER_WIZARD, &[]).await;

    let plan = t.plan_of(player, LEVEL_SIX, None).await.expect("a plan");
    assert!(plan.is_reimport);
    // A value the reader is sure of is listed only when it changes; one it
    // doubts or could not read stays, so the person can correct it.
    for field in plan
        .fields
        .iter()
        .filter(|f| f.certainty == PlanCertainty::Read)
    {
        assert_ne!(field.old, field.new, "{} is no change", field.path);
    }
    let paths = changed(&plan);
    assert!(paths.iter().any(|p| p.starts_with("classes")), "{paths:?}");
    assert!(paths.iter().any(|p| p.contains("hp_max")), "{paths:?}");
    assert!(
        !paths.iter().any(|p| p.starts_with("abilities.")),
        "{paths:?}"
    );
    assert!(plan.identical.iter().any(|p| p == "abilities.str"));

    let second = t.bring(player, LEVEL_SIX, &[]).await;
    let ids = [first.version_id.unwrap(), second.version_id.unwrap()];
    let rows: Vec<(Uuid, i32)> = sqlx::query!(
        "SELECT character_id, version_no FROM sheet_import_versions
         WHERE id = ANY($1) ORDER BY version_no ASC",
        &ids[..],
    )
    .fetch_all(&t.state.pg)
    .await
    .unwrap()
    .into_iter()
    .map(|r| (r.character_id, r.version_no))
    .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, rows[1].0, "the same brought character");
    assert_eq!((rows[0].1, rows[1].1), (1, 2));
    let history = actor_imports_impl(&t.state, player, false, t.actor)
        .await
        .unwrap();
    let mut numbers: Vec<_> = history.iter().map(|h| h.version_no).collect();
    numbers.sort();
    assert_eq!(numbers, vec![Some(1), Some(2)]);
}

#[tokio::test]
async fn play_state_is_kept_unless_the_person_names_it() {
    let t = table();
    let player = t.claimant().await;
    t.bring(player, FIGHTER_WIZARD, &[]).await;
    t.play();

    let plan = t.plan_of(player, LEVEL_SIX, None).await.expect("a plan");
    let kept: Vec<&str> = plan
        .kept_in_play
        .iter()
        .map(|k| k.target.as_str())
        .collect();
    assert!(
        kept.contains(&"resource_data.death_save_failures"),
        "{kept:?}"
    );
    t.bring(player, LEVEL_SIX, &[]).await;
    assert_eq!(
        t.resource("current_hp"),
        json!(7),
        "the table's hit points survive"
    );
    assert_eq!(t.resource("death_save_failures"), json!(1));
    assert_eq!(t.resource("spell_slots_used"), json!({ "level_1": 2 }));

    // Named, it is the sheet's again, and only what was named.
    t.bring(
        player,
        FIGHTER_WIZARD,
        &["resource_data.death_save_failures"],
    )
    .await;
    assert_eq!(t.resource("death_save_failures"), json!(0));
    assert_eq!(t.resource("current_hp"), json!(7), "only what was named");
}

#[tokio::test]
async fn content_adopted_since_uses_the_world_s_and_what_left_the_sheet_goes_on_accept() {
    let t = table();
    let player = t.claimant().await;
    t.bring(player, LEVEL_SIX, &[]).await;
    let shield = t.staged_spell("Shield");
    let mut conn = t.state.pg.acquire().await.unwrap();
    crate::staged_content::decide::adopt(&mut conn, t.gm, shield)
        .await
        .expect("the GM adopts Shield");
    drop(conn);

    // Back to level 5: the second-level spells are no longer on the sheet.
    let plan = t
        .plan_of(player, FIGHTER_WIZARD, None)
        .await
        .expect("a plan");
    let shield_change = plan
        .content
        .iter()
        .find(|c| c.kind == "spell" && c.name == "Shield")
        .expect("Shield is planned");
    assert!(
        matches!(shield_change.resolution, Resolution::World { .. }),
        "{:?}",
        shield_change.resolution
    );
    let removed: Vec<&str> = plan
        .content
        .iter()
        .filter(|c| c.removed)
        .map(|c| c.name.as_str())
        .collect();
    assert!(!removed.is_empty(), "the level-six spells leave");
    let before = t.ability_links();
    for name in &removed {
        assert!(
            before.iter().any(|l| l == name),
            "{name} is linked until accepted"
        );
    }

    // Declined: a preview unlinks nothing.
    assert_eq!(t.ability_links(), before);
    t.bring(player, FIGHTER_WIZARD, &[]).await;
    let after = t.ability_links();
    for name in &removed {
        assert!(
            !after.iter().any(|l| l == name),
            "{name} is unlinked on accept"
        );
    }
    assert!(after.iter().any(|l| l == "Shield"));
}

/// Spec 119 T092: an attack with nothing to ride on is staged as a feature,
/// and its link reads back as a feature. Brought in again, the sheet's
/// attack row is that link: it stays, and nothing is planned to leave.
#[tokio::test]
async fn a_reimport_keeps_an_attack_s_link() {
    const FIGHTER_FIVE: &[u8] =
        include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/fighter-5.pdf");
    let t = table();
    let player = t.claimant().await;
    t.bring(player, FIGHTER_FIVE, &[]).await;
    let before = t.ability_links();
    assert!(
        before.iter().any(|l| l == "Unarmed Strike"),
        "the attack is linked: {before:?}"
    );

    let plan = t.plan_of(player, FIGHTER_FIVE, None).await.expect("a plan");
    let unarmed: Vec<_> = plan
        .content
        .iter()
        .filter(|c| c.name == "Unarmed Strike")
        .collect();
    assert_eq!(unarmed.len(), 1, "one row: {unarmed:#?}");
    assert!(unarmed[0].linked && !unarmed[0].removed, "{unarmed:#?}");
    let removed: Vec<&str> = plan
        .content
        .iter()
        .filter(|c| c.removed)
        .map(|c| c.name.as_str())
        .collect();
    assert!(
        removed.is_empty(),
        "nothing leaves the same sheet: {removed:?}"
    );

    t.bring(player, FIGHTER_FIVE, &[]).await;
    assert_eq!(t.ability_links(), before, "every link survives");
}

#[path = "mutations_sheet_import_full_read_tests.rs"]
mod full_read;
#[path = "mutations_sheet_import_rollback_tests.rs"]
mod rollback;

#[path = "mutations_sheet_import_file_tests.rs"]
mod file;
