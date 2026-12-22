//! Spec 126 US1: what conditions and criticals do to an attack, for
//! `combat::attack_pg`. The rules are the `thunderforge-rules` and
//! `thunderforge-combat` crates' pure functions; this reads what they need
//! from the database and the system's manifest, inside the attack's own
//! transaction (one connection, never a second).

use std::collections::HashMap;

use thunderforge_canvas_core::roll_facets::Advantage;
use thunderforge_combat::critical::{
    self, CriticalDamage, CriticalRange, Widening, WideningSource,
};
use thunderforge_combat::records::{OUTCOME_CRITICAL, OUTCOME_HIT};
use thunderforge_dice::RollResolution;
use thunderforge_rules::block::RulesBlock;
use thunderforge_rules::conditions::{
    self, Edge, EffectiveConditions, RollInput, RollModification,
};
use thunderforge_rules::manifest::{Apply, CombatRules, RollEffectKind, RollSide, read_field_path};
use uuid::Uuid;

use crate::combat::weapon::Part;

/// What an attack's rules read once: both sides' conditions, the system's
/// combat rules, the attacker's sheet and the world's critical damage mode.
pub(crate) struct AttackRules {
    combat: CombatRules,
    attacker: Option<EffectiveConditions>,
    targets: HashMap<Uuid, EffectiveConditions>,
    actor_widening: Option<Widening>,
    world_mode: Option<CriticalDamage>,
}

impl AttackRules {
    pub(crate) async fn load_pg(
        conn: &mut sqlx::PgConnection,
        systems_dir: &str,
        world_id: Uuid,
        system_id: Option<&str>,
        attacker_actor: Option<Uuid>,
        targets: &[Uuid],
    ) -> Result<Self, sqlx::Error> {
        let manifest = system_id
            .and_then(|id| crate::world_system_settings::manifest_of_system(systems_dir, id));
        let combat = manifest
            .as_ref()
            .map(CombatRules::from_manifest)
            .unwrap_or_default();

        let target_actors = sqlx::query!(
            "SELECT token_id, actor_id FROM tokens WHERE token_id = ANY($1)",
            targets
        )
        .fetch_all(&mut *conn)
        .await?;
        let mut actors: Vec<Uuid> = attacker_actor.into_iter().collect();
        actors.extend(target_actors.iter().filter_map(|row| row.actor_id));
        let mut in_force =
            crate::actor_conditions::effective_by_actors_pg(conn, systems_dir, &actors).await?;
        let targets = target_actors
            .iter()
            .filter_map(|row| {
                let conditions = in_force.get(&row.actor_id?)?.clone();
                Some((row.token_id, conditions))
            })
            .collect();
        let attacker = attacker_actor.and_then(|actor| in_force.remove(&actor));

        let actor_widening = match (attacker_actor, combat.critical.as_ref()) {
            (Some(actor), Some(critical)) => match critical.range_from.as_deref() {
                Some(path) => {
                    let sheet = sqlx::query_scalar!(
                        r#"SELECT to_jsonb(d) AS "sheet!" FROM world_actor_system_data d
                           WHERE actor_id = $1 LIMIT 1"#,
                        actor
                    )
                    .fetch_optional(&mut *conn)
                    .await?;
                    sheet
                        .as_ref()
                        .and_then(|sheet| read_field_path(sheet, path))
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|from| u8::try_from(from).ok())
                        .map(|from| Widening {
                            from,
                            source: WideningSource::Actor,
                        })
                }
                None => None,
            },
            _ => None,
        };
        let world_mode =
            sqlx::query_scalar!("SELECT critical_damage FROM worlds WHERE id = $1", world_id)
                .fetch_optional(&mut *conn)
                .await?
                .flatten()
                .and_then(|mode| CriticalDamage::from_str_opt(&mode));
        Ok(Self {
            combat,
            attacker,
            targets,
            actor_widening,
            world_mode,
        })
    }

    /// FR-003: what the attacker's conditions forbid about this attack.
    pub(crate) fn forbidden(&self, cost: thunderforge_combat::attack::ActionCost) -> Vec<String> {
        self.attacker
            .as_ref()
            .map(|conditions| {
                crate::combat::attack::forbidden_flags(&conditions::restrictions(conditions), cost)
            })
            .unwrap_or_default()
    }

    /// What both sides' conditions do to one part's to-hit (R3, R11).
    pub(crate) fn modify_to_hit(
        &self,
        target: Option<Uuid>,
        measured: Option<f64>,
        declared: Option<bool>,
    ) -> RollModification {
        conditions::modify(&RollInput {
            kind: RollEffectKind::ToHit,
            check_id: None,
            check_group: None,
            roller: self.attacker.as_ref(),
            target: target.and_then(|t| self.targets.get(&t)),
            distance: crate::combat::attack::distance_for(measured, declared),
            source_in_sight: None,
        })
    }

    /// The attacker's choice combined with the conditions' under the
    /// system's rule. A system that does not shape rolls keeps the choice.
    pub(crate) fn advantage(
        &self,
        system_id: &str,
        chosen: Advantage,
        modification: &RollModification,
    ) -> Advantage {
        combined_advantage(
            crate::rolls::facets::facets_for(system_id).is_some(),
            self.combat.advantage,
            chosen,
            modification,
        )
    }

    /// The widest widening for this part: the attacker's sheet, or the
    /// ability's or item's own `rules.critical`.
    pub(crate) async fn widening_pg(
        &self,
        conn: &mut sqlx::PgConnection,
        part: &Part,
    ) -> Result<Option<Widening>, sqlx::Error> {
        if self.combat.critical.is_none() {
            return Ok(None);
        }
        let entry = match (part.ability_id, part.item_id) {
            (Some(id), _) => {
                sqlx::query_scalar!("SELECT rules FROM world_abilities WHERE id = $1", id)
                    .fetch_optional(&mut *conn)
                    .await?
                    .flatten()
                    .map(|rules| (rules, WideningSource::Ability))
            }
            (None, Some(id)) => {
                sqlx::query_scalar!("SELECT rules FROM world_items WHERE id = $1", id)
                    .fetch_optional(&mut *conn)
                    .await?
                    .flatten()
                    .map(|rules| (rules, WideningSource::Item))
            }
            (None, None) => None,
        };
        let own = entry.and_then(|(rules, source)| {
            let block: RulesBlock = serde_json::from_value(rules).ok()?;
            block.critical.map(|critical| Widening {
                from: critical.from,
                source,
            })
        });
        Ok(critical::widest(&[self.actor_widening, own]))
    }

    /// The outcome, critical included, and the facets that say why.
    pub(crate) fn judge(
        &self,
        has_target: bool,
        defence: Option<i32>,
        total: f64,
        to_hit: &RollResolution,
        widening: Option<Widening>,
        modification: &RollModification,
    ) -> (&'static str, Vec<String>) {
        let range = self.combat.critical.as_ref().map(|critical| CriticalRange {
            natural: critical.natural.clone(),
            widening,
        });
        critical::judge_critical(
            has_target,
            defence,
            total,
            critical::natural_face(to_hit),
            range.as_ref(),
            modification.crit_on_hit.as_deref(),
        )
    }

    /// The world's critical damage mode, else the system's default; `None`
    /// when the system declares no criticals.
    pub(crate) fn critical_mode(&self) -> Option<CriticalDamage> {
        let default = self.combat.critical.as_ref()?.damage;
        Some(self.world_mode.unwrap_or(default))
    }
}

/// [`AttackRules::advantage`], without the database.
pub(crate) fn combined_advantage(
    shapes_rolls: bool,
    rule: Option<thunderforge_rules::manifest::AdvantageRule>,
    chosen: Advantage,
    modification: &RollModification,
) -> Advantage {
    if !shapes_rolls {
        return chosen;
    }
    let edge = match chosen {
        Advantage::Normal => Edge::Normal,
        Advantage::Advantage => Edge::Advantage,
        Advantage::Disadvantage => Edge::Disadvantage,
    };
    match conditions::combine(rule, edge, modification) {
        Edge::Normal => Advantage::Normal,
        Edge::Advantage => Advantage::Advantage,
        Edge::Disadvantage => Advantage::Disadvantage,
    }
}

/// The formula less a condition's penalty (R3), untouched without one.
pub(crate) fn with_penalty(formula: &str, penalty: i32) -> String {
    if penalty == 0 {
        formula.to_string()
    } else {
        format!("{formula} - {penalty}")
    }
}

/// The facets naming what conditions did to a roll; a critical's own facet
/// is added only when it made the hit critical ([`AttackRules::judge`]).
pub(crate) fn reason_facets(modification: &RollModification) -> Vec<String> {
    modification
        .reasons
        .iter()
        .filter(|reason| reason.apply != Apply::CritOnHit)
        .map(|reason| reason.facet())
        .collect()
}

/// The facets of an attack roll: [`reason_facets`], each with whose
/// condition it is (`condition:<id>:<effect>:<attacker|target>`), so the
/// table reads "advantage: target is prone" (spec 126 US1).
pub(crate) fn attack_reason_facets(modification: &RollModification) -> Vec<String> {
    modification
        .reasons
        .iter()
        .filter(|reason| reason.apply != Apply::CritOnHit)
        .map(|reason| {
            let side = match reason.on {
                RollSide::RollsBy => "attacker",
                RollSide::RollsAgainst => "target",
            };
            format!("{}:{side}", reason.facet())
        })
        .collect()
}

/// Adds facets to a roll already recorded, in the same transaction.
pub(crate) async fn add_facets_pg(
    conn: &mut sqlx::PgConnection,
    roll_id: Uuid,
    facets: &[String],
) -> Result<(), sqlx::Error> {
    if facets.is_empty() {
        return Ok(());
    }
    sqlx::query!(
        "UPDATE world_roll_records SET facets = facets || $2::text[] WHERE id = $1",
        roll_id,
        facets,
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Whether an outcome is a hit of either kind.
pub(crate) fn is_hit(outcome: &str) -> bool {
    outcome == OUTCOME_HIT || outcome == OUTCOME_CRITICAL
}
