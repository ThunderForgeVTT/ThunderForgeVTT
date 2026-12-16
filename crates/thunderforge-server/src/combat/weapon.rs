//! What an attack is made with (spec 046 research R2): the ability or item,
//! whether the caller may use it, and the parts it makes.
//!
//! Beside `attack.rs`, which decides what an attack does; this decides what
//! it is. A multiattack (FR-044) is one weapon of several parts.

use std::collections::HashMap;

use diesel::PgConnection;
use diesel::prelude::*;
use uuid::Uuid;

use crate::combat::attack::{ActionCost, FightRefusal};
use crate::combat::reach::Reach;
use crate::models::{WorldAbility, WorldItem};
use crate::schema::{
    world_abilities, world_ability_effects, world_actor_abilities, world_actor_inventory,
    world_item_abilities, world_item_effects, world_items,
};

/// One attack an ability or item makes: its name and its formulas.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub(crate) ability_id: Option<Uuid>,
    pub(crate) item_id: Option<Uuid>,
    pub(crate) name: String,
    pub(crate) to_hit: String,
    pub(crate) damage: Vec<String>,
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

fn effects_of_ability(
    conn: &mut PgConnection,
    ability_id: Uuid,
) -> QueryResult<Vec<(String, String)>> {
    world_ability_effects::table
        .filter(world_ability_effects::ability_id.eq(ability_id))
        .order((
            world_ability_effects::sort_order,
            world_ability_effects::created_at,
        ))
        .select((
            world_ability_effects::effect_type,
            world_ability_effects::formula,
        ))
        .load(conn)
}

fn effects_of_item(conn: &mut PgConnection, item_id: Uuid) -> QueryResult<Vec<(String, String)>> {
    world_item_effects::table
        .filter(world_item_effects::item_id.eq(item_id))
        .order((
            world_item_effects::sort_order,
            world_item_effects::created_at,
        ))
        .select((world_item_effects::effect_type, world_item_effects::formula))
        .load(conn)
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
    effects: Vec<(String, String)>,
) -> Result<Part, FightRefusal> {
    // Which effects are the to-hit and the damage is the shared rules'
    // (`thunderforge_combat::attack`, ADR-113).
    let (to_hit, damage) = thunderforge_combat::attack::attack_formulas(&name, &effects)
        .map_err(FightRefusal::Invalid)?;
    Ok(Part {
        ability_id,
        item_id,
        name,
        to_hit,
        damage,
        reach,
        properties,
    })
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
pub(crate) fn find_weapon(
    conn: &mut PgConnection,
    world_id: Uuid,
    actor_id: Option<Uuid>,
    runs_the_world: bool,
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
) -> Result<Weapon, FightRefusal> {
    match find_world_weapon(
        conn,
        world_id,
        actor_id,
        runs_the_world,
        ability_id,
        item_id,
    ) {
        Err(FightRefusal::NotFound(sentence)) => {
            let Some(named) = ability_id.or(item_id) else {
                return Err(FightRefusal::NotFound(sentence));
            };
            match crate::staged_content::guard::named_by_attacker(
                conn,
                world_id,
                actor_id,
                runs_the_world,
                named,
            )? {
                Some(piece) => Err(FightRefusal::NotAdopted(piece)),
                None => Err(FightRefusal::NotFound(sentence)),
            }
        }
        found => found,
    }
}

fn find_world_weapon(
    conn: &mut PgConnection,
    world_id: Uuid,
    actor_id: Option<Uuid>,
    runs_the_world: bool,
    ability_id: Option<Uuid>,
    item_id: Option<Uuid>,
) -> Result<Weapon, FightRefusal> {
    let not_known = || FightRefusal::NotFound("That creature has no such attack".to_string());
    match (ability_id, item_id) {
        (Some(ability_id), None) => {
            let ability = world_abilities::table
                .filter(world_abilities::id.eq(ability_id))
                .filter(world_abilities::world_id.eq(world_id))
                .select(WorldAbility::as_select())
                .first::<WorldAbility>(conn)
                .optional()?
                .ok_or_else(not_known)?;
            if !runs_the_world {
                if ability.gm_only {
                    return Err(not_known());
                }
                let Some(actor_id) = actor_id else {
                    return Err(not_known());
                };
                let known = diesel::select(diesel::dsl::exists(
                    world_actor_abilities::table
                        .filter(world_actor_abilities::actor_id.eq(actor_id))
                        .filter(world_actor_abilities::ability_id.eq(ability_id)),
                ))
                .get_result::<bool>(conn)?;
                let carried = known
                    || diesel::select(diesel::dsl::exists(
                        world_item_abilities::table
                            .inner_join(
                                world_actor_inventory::table.on(world_actor_inventory::item_id
                                    .eq(world_item_abilities::item_id.nullable())),
                            )
                            .filter(world_actor_inventory::actor_id.eq(actor_id))
                            .filter(world_item_abilities::ability_id.eq(ability_id)),
                    ))
                    .get_result::<bool>(conn)?;
                if !carried {
                    return Err(not_known());
                }
            }
            Ok(Weapon::Ability(ability))
        }
        (None, Some(item_id)) => {
            let item = world_items::table
                .filter(world_items::id.eq(item_id))
                .filter(world_items::world_id.eq(world_id))
                .select(WorldItem::as_select())
                .first::<WorldItem>(conn)
                .optional()?
                .ok_or_else(not_known)?;
            if !runs_the_world {
                let Some(actor_id) = actor_id else {
                    return Err(not_known());
                };
                let held = diesel::select(diesel::dsl::exists(
                    world_actor_inventory::table
                        .filter(world_actor_inventory::actor_id.eq(actor_id))
                        .filter(world_actor_inventory::item_id.eq(item_id)),
                ))
                .get_result::<bool>(conn)?;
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

/// The parts one use of `weapon` makes (FR-044).
pub(crate) fn parts_of(
    conn: &mut PgConnection,
    world_id: Uuid,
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
                effects_of_ability(conn, a.id)?,
            )?,
            Weapon::Item(i) => part_from(
                None,
                Some(i.id),
                i.name.clone(),
                reach_of_item(i),
                i.properties.iter().flatten().cloned().collect(),
                effects_of_item(conn, i.id)?,
            )?,
        }]);
    }
    let abilities: HashMap<Uuid, WorldAbility> = world_abilities::table
        .filter(world_abilities::id.eq_any(&named))
        .filter(world_abilities::world_id.eq(world_id))
        .select(WorldAbility::as_select())
        .load::<WorldAbility>(conn)?
        .into_iter()
        .map(|a| (a.id, a))
        .collect();
    named
        .iter()
        .map(|id| {
            let ability = abilities.get(id).ok_or_else(|| {
                FightRefusal::NotFound("One of that multiattack's attacks is gone".to_string())
            })?;
            part_from(
                Some(ability.id),
                None,
                ability.name.clone(),
                reach_of_ability(ability),
                Vec::new(),
                effects_of_ability(conn, ability.id)?,
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Spec 109: the same reads through sqlx, beside the Diesel ones until those go
// (T035).
// ---------------------------------------------------------------------------

async fn effects_of_ability_pg(
    conn: &mut sqlx::PgConnection,
    ability_id: Uuid,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT effect_type, formula FROM world_ability_effects
         WHERE ability_id = $1 ORDER BY sort_order, created_at",
        ability_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.effect_type, row.formula))
    .collect())
}

async fn effects_of_item_pg(
    conn: &mut sqlx::PgConnection,
    item_id: Uuid,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    Ok(sqlx::query!(
        "SELECT effect_type, formula FROM world_item_effects
         WHERE item_id = $1 ORDER BY sort_order, created_at",
        item_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|row| (row.effect_type, row.formula))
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

/// [`find_weapon`] through sqlx (spec 109).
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

/// [`parts_of`] through sqlx (spec 109).
pub(crate) async fn parts_of_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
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
                effects_of_ability_pg(conn, a.id).await?,
            )?,
            Weapon::Item(i) => part_from(
                None,
                Some(i.id),
                i.name.clone(),
                reach_of_item(i),
                i.properties.iter().flatten().cloned().collect(),
                effects_of_item_pg(conn, i.id).await?,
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
            effects_of_ability_pg(conn, ability.id).await?,
        )?);
    }
    Ok(parts)
}
