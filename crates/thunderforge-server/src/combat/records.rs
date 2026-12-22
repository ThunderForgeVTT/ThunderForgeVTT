//! The rows an attack and an offer are kept in (spec 046 data-model.md).
//!
//! Beside the rules rather than in `models.rs`: nothing outside `combat` and
//! its GraphQL resolvers reads them, and none of them may be sent to a client
//! as it stands — every read goes through `combat::redaction` first.

use uuid::Uuid;

/// The words the rows are written in — outcomes, flags, kinds, an offer's
/// status and kind — are the shared rules' (`thunderforge_combat::records`),
/// so the server and the browser demo cannot spell one differently.
pub use thunderforge_combat::records::*;

#[derive(Debug, Clone)]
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

#[derive(Debug, Clone)]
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
    /// Spec 126: damage before a save's outcome halved it (R6).
    pub rolled_amount: Option<i32>,
    /// Spec 126 R10: `[{ type, rolled, applied, reasons }]`; for an
    /// `effect_end` offer, `{ reason }`.
    pub parts: Option<serde_json::Value>,
    /// Spec 126: the save it came from.
    pub save_id: Option<Uuid>,
    /// Spec 126: the effect it belongs to.
    pub effect_id: Option<Uuid>,
    /// Spec 126: a `condition` or `condition_end` offer's condition.
    pub condition_id: Option<String>,
    pub level: Option<i16>,
}

/// Write an attack row.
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

/// Write an offer row.
pub async fn insert_offer_pg(
    conn: &mut sqlx::PgConnection,
    r: &OfferRecord,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO world_offers (id, world_id, scene_id, attack_id, target_token_id,
             target_linked, kind, amount, status, resolved_by, resolved_on_behalf, resolved_at,
             created_by, updated_by, created_at, updated_at, rolled_amount, parts, save_id,
             effect_id, condition_id, level)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
             $18, $19, $20, $21, $22)",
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
        r.rolled_amount,
        r.parts,
        r.save_id,
        r.effect_id,
        r.condition_id,
        r.level,
    )
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// One attack row by id.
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

/// One offer row by id.
pub async fn offer_pg(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Option<OfferRecord>, sqlx::Error> {
    sqlx::query_as!(
        OfferRecord,
        "SELECT id, world_id, scene_id, attack_id, target_token_id, target_linked, kind, amount,
                status, resolved_by, resolved_on_behalf, resolved_at, created_by, updated_by,
                created_at, updated_at, rolled_amount, parts, save_id, effect_id,
                condition_id, level
         FROM world_offers WHERE id = $1",
        id,
    )
    .fetch_optional(&mut *conn)
    .await
}

/// The offers a save made, oldest first (spec 126).
pub async fn offers_of_save_pg(
    conn: &mut sqlx::PgConnection,
    save_id: Uuid,
) -> Result<Vec<OfferRecord>, sqlx::Error> {
    sqlx::query_as!(
        OfferRecord,
        "SELECT id, world_id, scene_id, attack_id, target_token_id, target_linked, kind, amount,
                status, resolved_by, resolved_on_behalf, resolved_at, created_by, updated_by,
                created_at, updated_at, rolled_amount, parts, save_id, effect_id,
                condition_id, level
         FROM world_offers WHERE save_id = $1 ORDER BY created_at, id",
        save_id,
    )
    .fetch_all(&mut *conn)
    .await
}
