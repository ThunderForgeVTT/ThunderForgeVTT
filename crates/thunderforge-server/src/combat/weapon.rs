//! What an attack is made with (spec 046 research R2): the ability or item,
//! whether the caller may use it, and the parts it makes.
//!
//! Beside `attack.rs`, which decides what an attack does; this decides what
//! it is. A multiattack (FR-044) is one weapon of several parts.

use std::collections::HashMap;

use uuid::Uuid;

use crate::combat::attack::{ActionCost, FightRefusal};
use crate::combat::reach::Reach;
use crate::models::{WorldAbility, WorldItem};

/// One attack an ability or item makes: its name and its formulas.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub(crate) ability_id: Option<Uuid>,
    pub(crate) item_id: Option<Uuid>,
    pub(crate) name: String,
    pub(crate) to_hit: String,
    pub(crate) damage: Vec<String>,
    /// Spec 126 US3: each damage formula's type, beside `damage`; `None`
    /// for untyped damage.
    pub(crate) damage_types: Vec<Option<String>>,
    pub(crate) reach: Reach,
    /// Spec 084 R6: the item's properties (`two_handed`); none for an ability.
    pub(crate) properties: Vec<String>,
}

/// What the attack is made with, once found.
pub(crate) enum Weapon {
    Ability(WorldAbility),
    Item(WorldItem),
}

impl Weapon {
    pub(crate) fn action_cost(&self) -> ActionCost {
        ActionCost::from_db_str(match self {
            Weapon::Ability(a) => &a.action_cost,
            Weapon::Item(i) => &i.action_cost,
        })
    }

    /// What a legendary action with it costs from the pool.
    pub(crate) fn legendary_cost(&self) -> i32 {
        match self {
            Weapon::Ability(a) => a.legendary_cost,
            Weapon::Item(i) => i.legendary_cost,
        }
    }

    fn multiattack(&self) -> Vec<Uuid> {
        match self {
            Weapon::Ability(a) => &a.multiattack,
            Weapon::Item(i) => &i.multiattack,
        }
        .iter()
        .flatten()
        .copied()
        .collect()
    }
}

/// What an ability says about its reach, range and line of sight.
fn reach_of_ability(a: &WorldAbility) -> Reach {
    Reach {
        reach: a.reach,
        range_normal: a.range_normal,
        range_long: a.range_long,
        needs_line_of_sight: a.needs_line_of_sight,
    }
}

fn reach_of_item(i: &WorldItem) -> Reach {
    Reach {
        reach: i.reach,
        range_normal: i.range_normal,
        range_long: i.range_long,
        needs_line_of_sight: i.needs_line_of_sight,
    }
}

fn part_from(
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
    name: String,
    reach: Reach,
    properties: Vec<String>,
    effects: Vec<Effect>,
) -> Result<Part, FightRefusal> {
    // Which effects are the to-hit and the damage is the shared rules'
    // (`thunderforge_combat::attack`, ADR-113).
    let pairs: Vec<(String, String)> = effects
        .iter()
        .map(|(kind, formula, _)| (kind.clone(), formula.clone()))
        .collect();
    let (to_hit, damage) = thunderforge_combat::attack::attack_formulas(&name, &pairs)
        .map_err(FightRefusal::Invalid)?;
    // The same effects `attack_formulas` took as damage, in its order.
    let damage_types = effects
        .iter()
        .filter(|(kind, formula, _)| kind == "damage" && !formula.trim().is_empty())
        .map(|(_, _, damage_type)| damage_type.clone())
        .collect();
    Ok(Part {
        ability_id,
        item_id,
        name,
        to_hit,
        damage,
        damage_types,
        reach,
        properties,
    })
}

/// An effect row as an attack reads it: its kind, formula and damage type.
pub(crate) type Effect = (String, String, Option<String>);

/// The to-hit and damage a link's stored attack names (spec 122), as the
/// world's effect rows hold them (`attack_roll`, `damage`), in order. None
/// unless it has a to-hit: a link with no to-hit leaves the entry's attack
/// whole.
pub(crate) fn link_effects(attack: Option<&serde_json::Value>) -> Vec<(String, String)> {
    link_effects_typed(attack)
        .into_iter()
        .map(|(kind, formula, _)| (kind, formula))
        .collect()
}

/// As `link_effects`, with each damage's type when the link names one
/// (`damage_type`).
fn link_effects_typed(attack: Option<&serde_json::Value>) -> Vec<Effect> {
    let effects: Vec<Effect> = attack
        .and_then(|a| a.get("effects"))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|effect| {
            let kind = effect
                .get("effect_type")?
                .as_str()?
                .trim()
                .to_ascii_lowercase();
            let formula = effect.get("formula")?.as_str()?.trim();
            let damage_type = effect
                .get("damage_type")
                .and_then(serde_json::Value::as_str)
                .map(|t| t.trim().to_lowercase())
                .filter(|t| !t.is_empty());
            (matches!(kind.as_str(), "attack_roll" | "damage")
                && !formula.is_empty()
                && formula.len() <= 200)
                .then(|| (kind, formula.to_string(), damage_type))
        })
        .take(16)
        .collect();
    if effects.iter().any(|(kind, _, _)| kind == "attack_roll") {
        effects
    } else {
        Vec::new()
    }
}

/// The entry's effects for this actor: the link's to-hit and damage in
/// place of the entry's, when the actor's link carries its own (spec 122
/// FR-013); everything else the entry's.
fn with_link(entry: Vec<Effect>, link: Option<&serde_json::Value>) -> Vec<Effect> {
    let own = link_effects_typed(link);
    if own.is_empty() {
        return entry;
    }
    let mut out = own;
    out.extend(entry.into_iter().filter(|(kind, _, _)| {
        !matches!(kind.to_ascii_lowercase().as_str(), "attack_roll" | "damage")
    }));
    out
}

/// The attack the actor's link to an ability keeps, if any.
async fn ability_link_attack_pg(
    conn: &mut sqlx::PgConnection,
    actor_id: Option<Uuid>,
    ability_id: Uuid,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    let Some(actor_id) = actor_id else {
        return Ok(None);
    };
    Ok(sqlx::query_scalar!(
        "SELECT attack FROM world_actor_abilities
         WHERE actor_id = $1 AND ability_id = $2 AND attack IS NOT NULL
         ORDER BY updated_at DESC LIMIT 1",
        actor_id,
        ability_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

/// The attack the actor's inventory entry for an item keeps, if any.
async fn item_link_attack_pg(
    conn: &mut sqlx::PgConnection,
    actor_id: Option<Uuid>,
    item_id: Uuid,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    let Some(actor_id) = actor_id else {
        return Ok(None);
    };
    Ok(sqlx::query_scalar!(
        "SELECT attack FROM world_actor_inventory
         WHERE actor_id = $1 AND item_id = $2 AND attack IS NOT NULL
         ORDER BY updated_at DESC LIMIT 1",
        actor_id,
        item_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

async fn effects_of_ability_pg(
    conn: &mut sqlx::PgConnection,
    ability_id: Uuid,
) -> Result<Vec<Effect>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT effect_type, formula, damage_type FROM world_ability_effects
         WHERE ability_id = $1 ORDER BY sort_order, created_at",
        ability_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.effect_type, row.formula, row.damage_type))
    .collect())
}

async fn effects_of_item_pg(
    conn: &mut sqlx::PgConnection,
    item_id: Uuid,
) -> Result<Vec<Effect>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT effect_type, formula, damage_type FROM world_item_effects
         WHERE item_id = $1 ORDER BY sort_order, created_at",
        item_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.effect_type, row.formula, row.damage_type))
    .collect())
}

async fn ability_in_world_pg(
    conn: &mut sqlx::PgConnection,
    ability_id: Uuid,
    world_id: Uuid,
) -> Result<Option<WorldAbility>, sqlx::Error> {
    sqlx::query_as!(
        WorldAbility,
        r#"SELECT id, world_id, name, description, classification, grade, gm_only,
                  created_by, updated_by, created_at, updated_at, reach, range_normal,
                  range_long, needs_line_of_sight, action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<Uuid>>",
                  origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_abilities WHERE id = $1 AND world_id = $2 LIMIT 1"#,
        ability_id,
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await
}

/// Find what the attack is made with, and whether this caller may use it.
///
/// A Game Master may use anything in the world. A player uses what the
/// attacker has: an ability its actor knows, an item in its actor's
/// inventory, or an ability one of those items carries. A Game-Master-only
/// ability is not there for a player at all (spec 025 FR-024b).
///
/// Spec 048 FR-036a: an id that is none of those but is a piece the world has
/// not adopted, held by the attacker, is refused as that, and says why.
pub(crate) async fn find_weapon_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    actor_id: Option<Uuid>,
    runs_the_world: bool,
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
) -> Result<Weapon, FightRefusal> {
    match find_world_weapon_pg(
        &mut *conn,
        world_id,
        actor_id,
        runs_the_world,
        ability_id,
        item_id,
    )
    .await
    {
        Err(FightRefusal::NotFound(sentence)) => {
            let Some(named) = ability_id.or(item_id) else {
                return Err(FightRefusal::NotFound(sentence));
            };
            match crate::staged_content::guard::named_by_attacker_pg(
                conn,
                world_id,
                actor_id,
                runs_the_world,
                named,
            )
            .await?
            {
                Some(piece) => Err(FightRefusal::NotAdopted(piece)),
                None => Err(FightRefusal::NotFound(sentence)),
            }
        }
        found => found,
    }
}

async fn find_world_weapon_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    actor_id: Option<Uuid>,
    runs_the_world: bool,
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
) -> Result<Weapon, FightRefusal> {
    let not_known = || FightRefusal::NotFound("That creature has no such attack".to_string());
    match (ability_id, item_id) {
        (Some(ability_id), None) => {
            let ability = ability_in_world_pg(&mut *conn, ability_id, world_id)
                .await?
                .ok_or_else(not_known)?;
            if !runs_the_world {
                if ability.gm_only {
                    return Err(not_known());
                }
                let Some(actor_id) = actor_id else {
                    return Err(not_known());
                };
                let known = sqlx::query_scalar!(
                    r#"SELECT EXISTS (SELECT 1 FROM world_actor_abilities
                                      WHERE actor_id = $1 AND ability_id = $2) AS "known!""#,
                    actor_id,
                    ability_id,
                )
                .fetch_one(&mut *conn)
                .await?;
                let carried = known
                    || sqlx::query_scalar!(
                        r#"SELECT EXISTS (
                               SELECT 1 FROM world_item_abilities ia
                               JOIN world_actor_inventory inv ON inv.item_id = ia.item_id
                               WHERE inv.actor_id = $1 AND ia.ability_id = $2
                           ) AS "carried!""#,
                        actor_id,
                        ability_id,
                    )
                    .fetch_one(&mut *conn)
                    .await?;
                if !carried {
                    return Err(not_known());
                }
            }
            Ok(Weapon::Ability(ability))
        }
        (None, Some(item_id)) => {
            let item = sqlx::query_as!(
                WorldItem,
                r#"SELECT id, world_id, name, description, icon_asset_id, created_by, created_at,
                          updated_at, reach, range_normal, range_long, needs_line_of_sight,
                          action_cost, legendary_cost,
                          multiattack AS "multiattack: Vec<Option<Uuid>>",
                          properties AS "properties: Vec<Option<String>>",
                          origin AS "origin: crate::compendium::origin::ContentOrigin", weight
                   FROM world_items WHERE id = $1 AND world_id = $2 LIMIT 1"#,
                item_id,
                world_id,
            )
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(not_known)?;
            if !runs_the_world {
                let Some(actor_id) = actor_id else {
                    return Err(not_known());
                };
                let held = sqlx::query_scalar!(
                    r#"SELECT EXISTS (SELECT 1 FROM world_actor_inventory
                                      WHERE actor_id = $1 AND item_id = $2) AS "held!""#,
                    actor_id,
                    item_id,
                )
                .fetch_one(&mut *conn)
                .await?;
                if !held {
                    return Err(not_known());
                }
            }
            Ok(Weapon::Item(item))
        }
        _ => Err(FightRefusal::Invalid(
            "Choose one ability or one item to attack with".to_string(),
        )),
    }
}

/// The parts one use of `weapon` makes (FR-044). With the attacker's
/// actor, each part rolls the numbers that actor's link keeps, where it
/// keeps its own (spec 122 FR-013).
pub(crate) async fn parts_of_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    actor_id: Option<Uuid>,
    weapon: &Weapon,
) -> Result<Vec<Part>, FightRefusal> {
    let named = weapon.multiattack();
    if named.is_empty() {
        return Ok(vec![match weapon {
            Weapon::Ability(a) => part_from(
                Some(a.id),
                None,
                a.name.clone(),
                reach_of_ability(a),
                Vec::new(),
                with_link(
                    effects_of_ability_pg(conn, a.id).await?,
                    ability_link_attack_pg(conn, actor_id, a.id).await?.as_ref(),
                ),
            )?,
            Weapon::Item(i) => part_from(
                None,
                Some(i.id),
                i.name.clone(),
                reach_of_item(i),
                i.properties.iter().flatten().cloned().collect(),
                with_link(
                    effects_of_item_pg(conn, i.id).await?,
                    item_link_attack_pg(conn, actor_id, i.id).await?.as_ref(),
                ),
            )?,
        }]);
    }
    let abilities: HashMap<Uuid, WorldAbility> = sqlx::query_as!(
        WorldAbility,
        r#"SELECT id, world_id, name, description, classification, grade, gm_only,
                  created_by, updated_by, created_at, updated_at, reach, range_normal,
                  range_long, needs_line_of_sight, action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<Uuid>>",
                  origin AS "origin: crate::compendium::origin::ContentOrigin"
           FROM world_abilities WHERE id = ANY($1) AND world_id = $2"#,
        &named[..],
        world_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|a| (a.id, a))
    .collect();
    let mut parts = Vec::with_capacity(named.len());
    for id in &named {
        let ability = abilities.get(id).ok_or_else(|| {
            FightRefusal::NotFound("One of that multiattack's attacks is gone".to_string())
        })?;
        parts.push(part_from(
            Some(ability.id),
            None,
            ability.name.clone(),
            reach_of_ability(ability),
            Vec::new(),
            with_link(
                effects_of_ability_pg(conn, ability.id).await?,
                ability_link_attack_pg(conn, actor_id, ability.id)
                    .await?
                    .as_ref(),
            ),
        )?);
    }
    Ok(parts)
}
