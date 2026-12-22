//! Attacks and offers as a viewer reads them (spec 046 contracts/fight.md §1,
//! §3).
//!
//! Every value here is built **for one viewer** from `combat::records` rows,
//! through `combat::redaction::SceneSight`. There is no `From<AttackRecord>`:
//! a conversion that did not ask who is looking is the way a hidden ogre's
//! name would reach a player, so the only constructors take a sight.

use std::collections::HashMap;

use async_graphql::{Enum, InputObject, SimpleObject};
use thunderforge_dice::{ResolutionKind, RollResolution};
use uuid::Uuid;

use crate::combat::attack::ActionCost;
use crate::combat::hit_points::HitPointChangeKind;
use crate::combat::records::*;
use crate::combat::redaction::SceneSight;
use crate::graphql::mutations_roll::PlaceholderBindingInput;
use crate::graphql::types::GraphQLRollResolution;
use crate::models::RollRecord;

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "AttackOutcome")]
pub enum AttackOutcome {
    Hit,
    /// Spec 126 (FR-007): a hit the system's critical rule made critical.
    Critical,
    Miss,
    NoDefence,
    NoTarget,
}

impl AttackOutcome {
    fn from_db_str(value: &str) -> Self {
        match value {
            OUTCOME_HIT => AttackOutcome::Hit,
            OUTCOME_CRITICAL => AttackOutcome::Critical,
            OUTCOME_MISS => AttackOutcome::Miss,
            OUTCOME_NO_DEFENCE => AttackOutcome::NoDefence,
            _ => AttackOutcome::NoTarget,
        }
    }
}

/// What an attack is recorded as having done that the table should know
/// (C3: never a refusal). Phase 7 sets reach, range and sight; Phases 8 and 9
/// the budget flags.
#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "AttackFlag")]
pub enum AttackFlag {
    OutOfReach,
    LongRange,
    BeyondRange,
    NoLineOfSight,
    NoReachDeclared,
    Overspent,
    LegendaryOnOwnTurn,
    /// Spec 126 (FR-005): a condition says the attacker may not take this
    /// action. Flagged, never refused.
    ConditionForbidsAction,
    ConditionForbidsBonusAction,
    ConditionForbidsReaction,
    /// Spec 126 (R11): a distance-dependent condition was judged on the
    /// distance the attacker declared.
    DistanceDeclared,
    /// Spec 126 (R11): a distance-dependent condition was not applied, the
    /// distance being unknown.
    DistanceUnknown,
}

impl AttackFlag {
    pub fn from_db_str(value: &str) -> Option<Self> {
        Some(match value {
            "out_of_reach" => AttackFlag::OutOfReach,
            "long_range" => AttackFlag::LongRange,
            "beyond_range" => AttackFlag::BeyondRange,
            "no_line_of_sight" => AttackFlag::NoLineOfSight,
            "no_reach_declared" => AttackFlag::NoReachDeclared,
            "overspent" => AttackFlag::Overspent,
            "legendary_on_own_turn" => AttackFlag::LegendaryOnOwnTurn,
            "condition_forbids_action" => AttackFlag::ConditionForbidsAction,
            "condition_forbids_bonus_action" => AttackFlag::ConditionForbidsBonusAction,
            "condition_forbids_reaction" => AttackFlag::ConditionForbidsReaction,
            "distance_declared" => AttackFlag::DistanceDeclared,
            "distance_unknown" => AttackFlag::DistanceUnknown,
            _ => return None,
        })
    }
}

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "OfferStatus")]
pub enum OfferStatus {
    Pending,
    Taken,
    Declined,
    Applied,
}

impl OfferStatus {
    fn from_db_str(value: &str) -> Self {
        match value {
            OFFER_TAKEN => OfferStatus::Taken,
            OFFER_DECLINED => OfferStatus::Declined,
            OFFER_APPLIED => OfferStatus::Applied,
            _ => OfferStatus::Pending,
        }
    }
}

/// Spec 126: what an offer would do when taken.
#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "OfferKind")]
pub enum OfferKind {
    Damage,
    Healing,
    /// Put the creature under `conditionId`.
    Condition,
    /// Lift the hold an effect has on the creature's `conditionId`.
    ConditionEnd,
    /// End an active effect (lost concentration, an incapacitated caster).
    EffectEnd,
}

impl OfferKind {
    fn from_db_str(value: &str) -> Self {
        match value {
            OFFER_HEALING => OfferKind::Healing,
            OFFER_CONDITION => OfferKind::Condition,
            OFFER_CONDITION_END => OfferKind::ConditionEnd,
            OFFER_EFFECT_END => OfferKind::EffectEnd,
            _ => OfferKind::Damage,
        }
    }
}

/// One side of an attack. `tokenId` null and `label` "Unknown" when this
/// viewer may not know it (contract §3).
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "AttackParty")]
pub struct GraphQLAttackParty {
    pub token_id: Option<Uuid>,
    pub label: String,
}

/// Spec 126 US3: one typed part of an offer's damage.
#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "OfferPart")]
pub struct GraphQLOfferPart {
    /// A damage type the system declares; null for untyped damage.
    pub damage_type: Option<String>,
    pub rolled: i32,
    pub applied: i32,
    /// `immune:fire`, `resistant:slashing`, `resistant_all:petrified`,
    /// `vulnerable:fire`, `half_on_success`, `untyped`.
    pub reasons: Vec<String>,
}

impl GraphQLOfferPart {
    /// The parts an offer row keeps.
    pub fn of(parts: Option<&serde_json::Value>) -> Vec<Self> {
        parts
            .cloned()
            .and_then(|value| {
                serde_json::from_value::<Vec<thunderforge_rules::traits::AdjustedPart>>(value).ok()
            })
            .unwrap_or_default()
            .into_iter()
            .map(|p| Self {
                damage_type: p.damage_type,
                rolled: p.rolled,
                applied: p.applied,
                reasons: p.reasons,
            })
            .collect()
    }
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "Offer")]
pub struct GraphQLOffer {
    pub id: Uuid,
    pub scene_id: Uuid,
    /// The attack it came from; null for a direct offer.
    pub attack_id: Option<Uuid>,
    /// Damage or healing; a condition, an ending or an effect's end is
    /// DAMAGE here and told apart by `offerKind`.
    pub kind: HitPointChangeKind,
    /// Spec 126: what taking it does.
    pub offer_kind: OfferKind,
    pub amount: i32,
    /// Spec 126: damage as rolled, before a save halved it.
    pub rolled_amount: Option<i32>,
    /// Spec 126 US3: each typed part of the damage, as rolled and as the
    /// target's traits left it, with why. Empty when its system declares
    /// no damage traits.
    pub parts: Vec<GraphQLOfferPart>,
    /// Spec 126: a condition offer's condition, or the one it ends.
    pub condition_id: Option<String>,
    pub level: Option<i32>,
    /// Spec 126: the save it came from.
    pub save_id: Option<Uuid>,
    /// Spec 126: the effect it belongs to.
    pub effect_id: Option<Uuid>,
    pub target: GraphQLAttackParty,
    pub status: OfferStatus,
    /// Who resolved it: their name, or "Game Master" when a Game Master
    /// resolved a player's offer on their behalf (FR-009).
    pub resolved_by: Option<String>,
    pub resolved_on_behalf: bool,
    /// Whether this viewer may take or decline it.
    pub may_resolve: bool,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "Attack")]
pub struct GraphQLAttack {
    pub id: Uuid,
    pub scene_id: Uuid,
    pub attacker: GraphQLAttackParty,
    /// Null when the attack was made at nothing.
    pub target: Option<GraphQLAttackParty>,
    /// Null when the attacker is redacted.
    pub ability_name: Option<String>,
    pub to_hit: GraphQLRollResolution,
    /// A hit's damage.
    pub damage: Option<GraphQLRollResolution>,
    /// Null when the target has none, or is redacted.
    pub defence: Option<i32>,
    pub outcome: AttackOutcome,
    /// System units, footprint to footprint (Phase 7).
    pub distance: Option<f64>,
    pub flags: Vec<AttackFlag>,
    /// Spec 126: why it was rolled and judged as it was: the facet ids of
    /// its to-hit and damage rolls (`condition:prone:advantage`,
    /// `critical:range:19:actor`, `critical_damage:roll_dice_twice`, …).
    pub reasons: Vec<String>,
    pub action_cost: ActionCost,
    /// Null on a miss, with no target, or when the system has no hit points.
    pub offer: Option<GraphQLOffer>,
    pub multiattack_of: Option<Uuid>,
    /// Spec 084: the missed attack this one rerolled, when it is a reroll.
    pub reroll_of: Option<Uuid>,
    pub created_at: chrono::NaiveDateTime,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "TurnCheck")]
pub struct GraphQLTurnCheck {
    pub allowed: bool,
    pub active_label: Option<String>,
}

#[derive(SimpleObject, Clone, Debug)]
#[graphql(name = "AttackPreview")]
pub struct GraphQLAttackPreview {
    pub distance: Option<f64>,
    pub flags: Vec<AttackFlag>,
    pub turn: GraphQLTurnCheck,
    /// The attack's reach, in `unit`; null when it declares none.
    pub reach: Option<f64>,
    pub range_normal: Option<f64>,
    pub range_long: Option<f64>,
    /// What the system's distances are in ("ft"). Empty when nothing was
    /// measured.
    pub unit: String,
}

#[derive(InputObject, Clone, Debug)]
pub struct AttackInput {
    /// The creature attacking. Exactly one of `attackerTokenId` and
    /// `lairCombatantId`.
    pub attacker_token_id: Option<Uuid>,
    /// A lair acting on its count (spec 046 US6): its combatant. Game Master
    /// only; nothing is measured from a lair, and nothing of it is hidden.
    pub lair_combatant_id: Option<Uuid>,
    /// Exactly one of `abilityId` and `itemId`.
    pub ability_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    /// Null: a roll into the air, which offers and applies nothing.
    pub target_token_id: Option<Uuid>,
    /// Per part of a multiattack; overrides `targetTokenId` for that part.
    pub targets: Option<Vec<Uuid>>,
    /// Defaults to the ability's. `REACTION` is not held to the turn.
    pub action_cost: Option<ActionCost>,
    pub bindings: Option<Vec<PlaceholderBindingInput>>,
    /// Spec 084: every part's to-hit rolled with advantage or disadvantage.
    #[graphql(default_with = "Some(crate::graphql::types::GraphQLAdvantage::Normal)")]
    pub advantage: Option<crate::graphql::types::GraphQLAdvantage>,
    /// Spec 126 R11: with nothing measured on the board, whether the target
    /// is within the distance a condition's effect names. Null: unknown, and
    /// a distance-bound effect is left out.
    pub declared_within_feet: Option<bool>,
}

impl AttackInput {
    /// The request, or why it names no attacker, or two.
    pub fn into_request(
        self,
    ) -> Result<crate::combat::attack::AttackRequest, async_graphql::Error> {
        use crate::combat::attack::Attacker;
        let attacker = match (self.attacker_token_id, self.lair_combatant_id) {
            (Some(token_id), None) => Attacker::Token(token_id),
            (None, Some(combatant_id)) => Attacker::Lair(combatant_id),
            _ => {
                return Err(async_graphql::Error::new(
                    "Choose one creature or one lair to attack with",
                ));
            }
        };
        Ok(crate::combat::attack::AttackRequest {
            attacker,
            ability_id: self.ability_id,
            item_id: self.item_id,
            target_token_id: self.target_token_id,
            targets: self.targets,
            action_cost: self.action_cost,
            bindings: self
                .bindings
                .unwrap_or_default()
                .into_iter()
                .map(|b| (b.name, b.value))
                .collect(),
            advantage: self.advantage.unwrap_or_default().into(),
            declared_within_feet: self.declared_within_feet,
        })
    }
}

/// What an ability or an item is as an attack (research R2), flattened onto
/// `Ability` and `Item`.
#[derive(SimpleObject, Clone, Debug)]
pub struct GraphQLAttackFields {
    pub reach: Option<f64>,
    pub range_normal: Option<f64>,
    pub range_long: Option<f64>,
    pub needs_line_of_sight: bool,
    pub action_cost: ActionCost,
    pub legendary_cost: i32,
    pub multiattack: Vec<Uuid>,
    /// Spec 084 research R6: the pack's item properties this is marked
    /// with (`two_handed`). Always empty for an ability.
    pub properties: Vec<String>,
}

impl Default for GraphQLAttackFields {
    /// What a row written before these columns reads as.
    fn default() -> Self {
        GraphQLAttackFields {
            reach: None,
            range_normal: None,
            range_long: None,
            needs_line_of_sight: true,
            action_cost: ActionCost::Action,
            legendary_cost: 1,
            multiattack: Vec::new(),
            properties: Vec::new(),
        }
    }
}

impl GraphQLAttackFields {
    #[allow(clippy::too_many_arguments)]
    pub fn from_columns(
        reach: Option<f64>,
        range_normal: Option<f64>,
        range_long: Option<f64>,
        needs_line_of_sight: bool,
        action_cost: &str,
        legendary_cost: i32,
        multiattack: &[Option<Uuid>],
    ) -> Self {
        GraphQLAttackFields {
            reach,
            range_normal,
            range_long,
            needs_line_of_sight,
            action_cost: ActionCost::from_db_str(action_cost),
            legendary_cost,
            multiattack: multiattack.iter().flatten().copied().collect(),
            properties: Vec::new(),
        }
    }

    /// An item's properties, which an ability has none of.
    pub fn with_properties(mut self, properties: &[Option<String>]) -> Self {
        self.properties = properties.iter().flatten().cloned().collect();
        self
    }
}

/// Setting what an ability or item is as an attack. Every field is written:
/// a null reach clears it.
#[derive(InputObject, Clone, Debug)]
pub struct AttackFieldsInput {
    pub reach: Option<f64>,
    pub range_normal: Option<f64>,
    pub range_long: Option<f64>,
    pub needs_line_of_sight: bool,
    pub action_cost: ActionCost,
    pub legendary_cost: i32,
    pub multiattack: Vec<Uuid>,
    /// Spec 084: the pack's item properties, for an item only. Absent leaves
    /// them as they are; an id the world's system does not declare is refused.
    pub properties: Option<Vec<String>>,
}

impl AttackFieldsInput {
    /// The rules the columns' CHECKs hold, said as sentences.
    pub fn check(&self) -> Result<(), String> {
        for (name, value) in [
            ("Reach", self.reach),
            ("Normal range", self.range_normal),
            ("Long range", self.range_long),
        ] {
            if value.is_some_and(|v| !v.is_finite() || v < 0.0) {
                return Err(format!("{name} cannot be negative"));
            }
        }
        if let (Some(normal), Some(long)) = (self.range_normal, self.range_long)
            && long < normal
        {
            return Err("Long range cannot be shorter than normal range".to_string());
        }
        if self.legendary_cost < 0 {
            return Err("A legendary cost cannot be negative".to_string());
        }
        Ok(())
    }
}

fn resolution_of(row: &RollRecord) -> GraphQLRollResolution {
    let resolution: RollResolution =
        serde_json::from_value(row.detail.clone()).unwrap_or(RollResolution {
            formula: row.formula.clone(),
            dice: Vec::new(),
            kind: ResolutionKind::Total(row.result_value),
        });
    GraphQLRollResolution {
        outcome: super::types_dice::stored_outcome(row),
        ..GraphQLRollResolution::from(&resolution)
    }
}

fn missing_roll() -> GraphQLRollResolution {
    GraphQLRollResolution::from(&RollResolution {
        formula: String::new(),
        dice: Vec::new(),
        kind: ResolutionKind::Total(0.0),
    })
}

/// Sights per scene, loaded once for a batch of answers.
pub struct Sights<'a> {
    systems_dir: &'a str,
    viewer: Uuid,
    is_admin: bool,
    by_scene: HashMap<Uuid, SceneSight>,
}

impl<'a> Sights<'a> {
    pub fn new(systems_dir: &'a str, viewer: Uuid, is_admin: bool) -> Self {
        Sights {
            systems_dir,
            viewer,
            is_admin,
            by_scene: HashMap::new(),
        }
    }

    /// [`Self::for_scene`] through sqlx (spec 109).
    async fn for_scene_pg(
        &mut self,
        conn: &mut sqlx::PgConnection,
        scene_id: Uuid,
    ) -> Result<&SceneSight, sqlx::Error> {
        if !self.by_scene.contains_key(&scene_id) {
            let sight = SceneSight::for_viewer_pg(
                conn,
                self.systems_dir,
                self.viewer,
                self.is_admin,
                scene_id,
            )
            .await?;
            self.by_scene.insert(scene_id, sight);
        }
        Ok(&self.by_scene[&scene_id])
    }
}

impl Sights<'_> {
    /// One creature on `scene_id` as this viewer may name it (spec 126:
    /// a save's target).
    pub async fn party_pg(
        &mut self,
        conn: &mut sqlx::PgConnection,
        scene_id: Uuid,
        token_id: Option<Uuid>,
        label: &str,
    ) -> Result<GraphQLAttackParty, sqlx::Error> {
        let sight = self.for_scene_pg(conn, scene_id).await?;
        Ok(party(sight, token_id, label))
    }

    pub fn viewer(&self) -> (Uuid, bool) {
        (self.viewer, self.is_admin)
    }
}

fn party(sight: &SceneSight, token_id: Option<Uuid>, label: &str) -> GraphQLAttackParty {
    let party = sight.party(token_id, label);
    GraphQLAttackParty {
        token_id: party.token_id,
        label: party.label,
    }
}

/// One attack, as `sight`'s viewer may read it.
fn attack_for(
    sight: &SceneSight,
    rolls: &HashMap<Uuid, RollRecord>,
    offers: &mut HashMap<Uuid, GraphQLOffer>,
    record: AttackRecord,
) -> GraphQLAttack {
    // A lair has nothing to hide: every seat is told its name and what it
    // used (`combat::lair`). A creature is judged by the board.
    let lair = record.attacker_kind == KIND_LAIR;
    let attacker = if lair {
        GraphQLAttackParty {
            token_id: None,
            label: record.attacker_label.clone(),
        }
    } else {
        party(sight, record.attacker_token_id, &record.attacker_label)
    };
    let attacker_known = lair || sight.may_know(record.attacker_token_id);
    let target = record
        .target_label
        .as_deref()
        .map(|label| party(sight, record.target_token_id, label));
    let target_known = record.target_label.is_some() && sight.may_know(record.target_token_id);
    let runs_the_world = sight.runs_the_world();
    GraphQLAttack {
        id: record.id,
        scene_id: record.scene_id,
        attacker,
        target,
        ability_name: attacker_known.then(|| record.ability_name.clone()),
        to_hit: record
            .to_hit_roll_id
            .and_then(|id| rolls.get(&id))
            .map(resolution_of)
            .unwrap_or_else(missing_roll),
        damage: record
            .damage_roll_id
            .and_then(|id| rolls.get(&id))
            .map(resolution_of),
        defence: if target_known { record.defence } else { None },
        outcome: AttackOutcome::from_db_str(&record.outcome),
        distance: record.distance,
        flags: record
            .flags
            .iter()
            .flatten()
            .filter_map(|f| AttackFlag::from_db_str(f))
            // "No reach declared" is a note to the Game Master about their
            // own content (research R2), not something the table is told.
            .filter(|f| runs_the_world || *f != AttackFlag::NoReachDeclared)
            .collect(),
        reasons: [record.to_hit_roll_id, record.damage_roll_id]
            .into_iter()
            .flatten()
            .filter_map(|id| rolls.get(&id))
            .flat_map(|roll| roll.facets.iter().flatten().cloned())
            .collect(),
        action_cost: ActionCost::from_db_str(&record.action_cost),
        offer: offers.remove(&record.id),
        multiattack_of: record.multiattack_of,
        reroll_of: record.reroll_of,
        created_at: record.created_at,
    }
}

/// Attack rows by id, in no particular order (spec 109).
pub async fn attacks_by_ids_pg(
    conn: &mut sqlx::PgConnection,
    ids: &[Uuid],
) -> Result<Vec<AttackRecord>, sqlx::Error> {
    sqlx::query_as!(
        AttackRecord,
        r#"SELECT id, world_id, scene_id, combat_id, attacker_token_id, target_token_id,
                  attacker_label, target_label, ability_id, item_id, ability_name,
                  multiattack_of, to_hit_roll_id, damage_roll_id, defence, outcome, distance,
                  flags AS "flags: Vec<Option<String>>", action_cost, created_by, updated_by,
                  created_at, updated_at, attacker_kind, reroll_of
           FROM world_attacks WHERE id = ANY($1)"#,
        ids,
    )
    .fetch_all(&mut *conn)
    .await
}

/// Offers, as `sights`' viewer may read them.
pub async fn build_offers_pg(
    conn: &mut sqlx::PgConnection,
    sights: &mut Sights<'_>,
    offers: Vec<OfferRecord>,
) -> Result<Vec<GraphQLOffer>, sqlx::Error> {
    let resolvers: Vec<Uuid> = offers.iter().filter_map(|o| o.resolved_by).collect();
    let names: HashMap<Uuid, String> = sqlx::query!(
        "SELECT id, username FROM users WHERE id = ANY($1)",
        &resolvers[..],
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.username))
    .collect();
    let mut out = Vec::with_capacity(offers.len());
    for offer in offers {
        let label = crate::combat::attack::token_label_pg(&mut *conn, offer.target_token_id)
            .await
            .unwrap_or_else(|_| crate::combat::redaction::UNKNOWN.to_string());
        let may_resolve = crate::combat::offers::may_resolve_pg(
            &mut *conn,
            sights.viewer,
            sights.is_admin,
            &offer,
        )
        .await?;
        let sight = sights.for_scene_pg(&mut *conn, offer.scene_id).await?;
        let target = party(sight, Some(offer.target_token_id), &label);
        let resolved_by = if offer.resolved_on_behalf {
            Some("Game Master".to_string())
        } else {
            offer.resolved_by.and_then(|id| names.get(&id).cloned())
        };
        out.push(GraphQLOffer {
            id: offer.id,
            scene_id: offer.scene_id,
            attack_id: offer.attack_id,
            kind: if offer.kind == OFFER_HEALING {
                HitPointChangeKind::Healing
            } else {
                HitPointChangeKind::Damage
            },
            offer_kind: OfferKind::from_db_str(&offer.kind),
            amount: offer.amount,
            rolled_amount: offer.rolled_amount,
            parts: GraphQLOfferPart::of(offer.parts.as_ref()),
            condition_id: offer.condition_id.clone(),
            level: offer.level.map(i32::from),
            save_id: offer.save_id,
            effect_id: offer.effect_id,
            target,
            status: OfferStatus::from_db_str(&offer.status),
            resolved_by,
            resolved_on_behalf: offer.resolved_on_behalf,
            may_resolve: may_resolve && offer.status == OFFER_PENDING,
            created_at: offer.created_at,
        });
    }
    Ok(out)
}

/// Attacks, as `sights`' viewer may read them, in the order given.
pub async fn build_attacks_pg(
    conn: &mut sqlx::PgConnection,
    sights: &mut Sights<'_>,
    records: Vec<AttackRecord>,
) -> Result<Vec<GraphQLAttack>, sqlx::Error> {
    let roll_ids: Vec<Uuid> = records
        .iter()
        .flat_map(|r| [r.to_hit_roll_id, r.damage_roll_id])
        .flatten()
        .collect();
    let rolls: HashMap<Uuid, RollRecord> = sqlx::query_as!(
        RollRecord,
        r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                  result_value, created_at, outcome, visibility, label, revealed_at,
                  revealed_by, actor_id, roll_kind, check_id,
                  facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                  speaker_token_id, speaker_label
           FROM world_roll_records WHERE id = ANY($1)"#,
        &roll_ids[..],
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|r| (r.id, r))
    .collect();
    let attack_ids: Vec<Uuid> = records.iter().map(|r| r.id).collect();
    let offer_rows = sqlx::query_as!(
        OfferRecord,
        "SELECT id, world_id, scene_id, attack_id, target_token_id, target_linked, kind, amount,
                status, resolved_by, resolved_on_behalf, resolved_at, created_by, updated_by,
                created_at, updated_at, rolled_amount, parts, save_id, effect_id,
                condition_id, level
         FROM world_offers WHERE attack_id = ANY($1)",
        &attack_ids[..],
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut offers: HashMap<Uuid, GraphQLOffer> = HashMap::new();
    for offer in build_offers_pg(&mut *conn, sights, offer_rows).await? {
        if let Some(attack_id) = offer.attack_id {
            offers.insert(attack_id, offer);
        }
    }

    let mut out = Vec::with_capacity(records.len());
    for record in records {
        let sight = sights.for_scene_pg(&mut *conn, record.scene_id).await?;
        out.push(attack_for(sight, &rolls, &mut offers, record));
    }
    Ok(out)
}
