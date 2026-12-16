//! The rows an attack and an offer are kept in (spec 046 data-model.md).
//!
//! Beside the rules rather than in `models.rs`: nothing outside `combat` and
//! its GraphQL resolvers reads them, and none of them may be sent to a client
//! as it stands — every read goes through `combat::redaction` first.

use diesel::prelude::*;
use uuid::Uuid;

use crate::schema::{world_attacks, world_offers};

/// The words the rows are written in — outcomes, flags, kinds, an offer's
/// status and kind — are the shared rules' (`thunderforge_combat::records`),
/// so the server and the browser demo cannot spell one differently.
pub use thunderforge_combat::records::*;

#[derive(Queryable, Selectable, Insertable, Debug, Clone)]
#[diesel(table_name = world_attacks)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct AttackRecord {
    pub id: Uuid,
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub combat_id: Option<Uuid>,
    pub attacker_token_id: Option<Uuid>,
    pub target_token_id: Option<Uuid>,
    pub attacker_label: String,
    pub target_label: Option<String>,
    pub ability_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub ability_name: String,
    pub multiattack_of: Option<Uuid>,
    pub to_hit_roll_id: Option<Uuid>,
    pub damage_roll_id: Option<Uuid>,
    pub defence: Option<i32>,
    pub outcome: String,
    pub distance: Option<f64>,
    pub flags: Vec<Option<String>>,
    pub action_cost: String,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
    /// `creature`, or `lair` for a lair's action (no attacker token).
    pub attacker_kind: String,
    /// Spec 084: the missed attack this row replaces, when it is a reroll.
    pub reroll_of: Option<Uuid>,
}

#[derive(Queryable, Selectable, Insertable, Debug, Clone)]
#[diesel(table_name = world_offers)]
#[diesel(check_for_backend(diesel::pg::Pg))]
pub struct OfferRecord {
    pub id: Uuid,
    pub world_id: Uuid,
    pub scene_id: Uuid,
    pub attack_id: Option<Uuid>,
    pub target_token_id: Uuid,
    pub target_linked: bool,
    pub kind: String,
    pub amount: i32,
    pub status: String,
    pub resolved_by: Option<Uuid>,
    pub resolved_on_behalf: bool,
    pub resolved_at: Option<chrono::NaiveDateTime>,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: chrono::NaiveDateTime,
    pub updated_at: chrono::NaiveDateTime,
}

/// Write an attack row (spec 109: the sqlx path of `insert_into(world_attacks)`).
pub async fn insert_attack_pg(
    conn: &mut sqlx::PgConnection,
    r: &AttackRecord,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_attacks (id, world_id, scene_id, combat_id, attacker_token_id,
             target_token_id, attacker_label, target_label, ability_id, item_id, ability_name,
             multiattack_of, to_hit_roll_id, damage_roll_id, defence, outcome, distance, flags,
             action_cost, created_by, updated_by, created_at, updated_at, attacker_kind,
             reroll_of)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
             $18, $19, $20, $21, $22, $23, $24, $25)",
        r.id,
        r.world_id,
        r.scene_id,
        r.combat_id,
        r.attacker_token_id,
        r.target_token_id,
        r.attacker_label,
        r.target_label,
        r.ability_id,
        r.item_id,
        r.ability_name,
        r.multiattack_of,
        r.to_hit_roll_id,
        r.damage_roll_id,
        r.defence,
        r.outcome,
        r.distance,
        &r.flags as &[Option<String>],
        r.action_cost,
        r.created_by,
        r.updated_by,
        r.created_at,
        r.updated_at,
        r.attacker_kind,
        r.reroll_of,
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// Write an offer row (spec 109: the sqlx path of `insert_into(world_offers)`).
pub async fn insert_offer_pg(
    conn: &mut sqlx::PgConnection,
    r: &OfferRecord,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_offers (id, world_id, scene_id, attack_id, target_token_id,
             target_linked, kind, amount, status, resolved_by, resolved_on_behalf, resolved_at,
             created_by, updated_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
        r.id,
        r.world_id,
        r.scene_id,
        r.attack_id,
        r.target_token_id,
        r.target_linked,
        r.kind,
        r.amount,
        r.status,
        r.resolved_by,
        r.resolved_on_behalf,
        r.resolved_at,
        r.created_by,
        r.updated_by,
        r.created_at,
        r.updated_at,
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// One attack row by id, through sqlx (spec 109).
pub async fn attack_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<AttackRecord>, sqlx::Error> {
    sqlx::query_as!(
        AttackRecord,
        r#"SELECT id, world_id, scene_id, combat_id, attacker_token_id, target_token_id,
                  attacker_label, target_label, ability_id, item_id, ability_name,
                  multiattack_of, to_hit_roll_id, damage_roll_id, defence, outcome, distance,
                  flags AS "flags: Vec<Option<String>>", action_cost, created_by, updated_by,
                  created_at, updated_at, attacker_kind, reroll_of
           FROM world_attacks WHERE id = $1"#,
        id,
    )
    .fetch_optional(&mut *conn)
    .await
}

/// One offer row by id, through sqlx (spec 109).
pub async fn offer_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<OfferRecord>, sqlx::Error> {
    sqlx::query_as!(
        OfferRecord,
        "SELECT id, world_id, scene_id, attack_id, target_token_id, target_linked, kind, amount,
                status, resolved_by, resolved_on_behalf, resolved_at, created_by, updated_by,
                created_at, updated_at
         FROM world_offers WHERE id = $1",
        id,
    )
    .fetch_optional(&mut *conn)
    .await
}
