//! Spec 126 US1: what an actor's conditions do to a check or save they roll
//! (R3): advantage, disadvantage, a penalty, an automatic failure. The rule
//! is `thunderforge_rules::conditions::modify`; this reads what it needs.

use thunderforge_canvas_core::roll_facets::Advantage;
use thunderforge_rules::conditions::{self, Distance, RollInput, RollModification};
use thunderforge_rules::manifest::{CombatRules, RollEffectKind};
use uuid::Uuid;

use crate::rules::attack::{combined_advantage, reason_facets, with_penalty};

/// A check's formula, advantage and facets once the roller's conditions
/// have had their say.
pub(crate) struct CheckRules {
    pub(crate) advantage: Advantage,
    modification: RollModification,
}

impl CheckRules {
    /// Reads the actor's conditions on `conn` and applies them to the
    /// check `check_id` (in `check_group`) rolled with `chosen`.
    pub(crate) async fn load_pg(
        conn: &mut sqlx::PgConnection,
        systems_dir: &str,
        system_id: &str,
        actor_id: Uuid,
        check_id: &str,
        check_group: Option<&str>,
        chosen: Advantage,
    ) -> Result<Self, sqlx::Error> {
        let mut in_force =
            crate::actor_conditions::effective_by_actors_pg(conn, systems_dir, &[actor_id]).await?;
        let roller = in_force.remove(&actor_id);
        let modification = conditions::modify(&RollInput {
            kind: RollEffectKind::Check,
            check_id: Some(check_id),
            check_group,
            roller: roller.as_ref(),
            target: None,
            distance: Distance::Unknown,
            source_in_sight: None,
        });
        let rule = crate::world_system_settings::manifest_of_system(systems_dir, system_id)
            .map(|manifest| CombatRules::from_manifest(&manifest))
            .and_then(|rules| rules.advantage);
        let advantage = combined_advantage(
            crate::rolls::facets::facets_for(system_id).is_some(),
            rule,
            chosen,
            &modification,
        );
        Ok(Self {
            advantage,
            modification,
        })
    }

    /// The shaped formula less any penalty.
    pub(crate) fn formula(&self, shaped: &str) -> String {
        with_penalty(shaped, self.modification.penalty)
    }

    /// The facets naming what the conditions did.
    pub(crate) fn facets(&self) -> Vec<String> {
        reason_facets(&self.modification)
    }
}
