//! Spec 119 T019, T022, T032: what the export leaves unsaid keeps the
//! table's value on a re-import, a feature's choice is linked with it, and
//! a rollback restores the choice it replaced. On the invented
//! `wizard11-cleric1.pdf`, which marks no spell prepared and no item
//! equipped.

use super::*;
use crate::sheet_import::rollback::roll_back_actor_impl;

const WIZARD_CLERIC: &[u8] =
    include_bytes!("../../../../packs/systems/dnd5e/sheet/tests/fixtures/wizard11-cleric1.pdf");

impl Table {
    async fn ability(&self, name: &str) -> (Option<bool>, Option<String>) {
        let row = sqlx::query!(
            "SELECT prepared, choice FROM world_actor_abilities
             WHERE actor_id = $1 AND ability_name_snapshot = $2",
            self.actor,
            name,
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap_or_else(|e| panic!("{name} is linked: {e}"));
        (row.prepared, row.choice)
    }

    async fn equipped(&self, name: &str) -> bool {
        sqlx::query_scalar!(
            "SELECT equipped FROM world_actor_inventory
             WHERE actor_id = $1 AND item_name_snapshot = $2",
            self.actor,
            name,
        )
        .fetch_one(&self.state.pg)
        .await
        .unwrap_or_else(|e| panic!("{name} is carried: {e}"))
    }

    /// The table prepares a spell, equips an item and changes a choice.
    async fn play_the_sheet(&self) {
        sqlx::query!(
            "UPDATE world_actor_abilities SET prepared = true
             WHERE actor_id = $1 AND ability_name_snapshot = 'Shield'",
            self.actor,
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        sqlx::query!(
            "UPDATE world_actor_abilities SET choice = 'Thaumaturge'
             WHERE actor_id = $1 AND ability_name_snapshot = 'Divine Order'",
            self.actor,
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
        sqlx::query!(
            "UPDATE world_actor_inventory SET equipped = true
             WHERE actor_id = $1 AND item_name_snapshot = 'Dagger'",
            self.actor,
        )
        .execute(&self.state.pg)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn what_the_sheet_leaves_unsaid_keeps_the_table_s_value() {
    let t = table();
    let player = t.claimant().await;
    t.bring(player, WIZARD_CLERIC, &[]).await;
    // First import: the choice is linked, nothing is said about prepared,
    // and a new item starts unequipped.
    assert_eq!(
        t.ability("Divine Order").await,
        (None, Some("Protector".to_string()))
    );
    assert_eq!(t.ability("Shield").await.0, None);
    assert!(!t.equipped("Dagger").await);

    t.play_the_sheet().await;
    let again = t.bring(player, WIZARD_CLERIC, &[]).await;
    // FR-012 and FR-024: unsaid stays as the table has it.
    assert_eq!(t.ability("Shield").await.0, Some(true));
    assert!(t.equipped("Dagger").await);
    // A choice the sheet does say is the sheet's.
    assert_eq!(
        t.ability("Divine Order").await.1.as_deref(),
        Some("Protector")
    );

    // Rolling that import back restores the choice it replaced.
    roll_back_actor_impl(&t.state, &systems_dir(), t.gm, false, t.actor, again.id)
        .await
        .expect("the GM rolls back");
    assert_eq!(
        t.ability("Divine Order").await.1.as_deref(),
        Some("Thaumaturge")
    );
}

#[tokio::test]
async fn a_dagger_listed_twice_is_one_entry_of_two() {
    let t = table();
    let player = t.claimant().await;
    t.bring(player, WIZARD_CLERIC, &[]).await;
    let rows = sqlx::query!(
        "SELECT quantity FROM world_actor_inventory
         WHERE actor_id = $1 AND item_name_snapshot = 'Dagger'",
        t.actor,
    )
    .fetch_all(&t.state.pg)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].quantity, 2);
}
