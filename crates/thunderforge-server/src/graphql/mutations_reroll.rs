//! Spec 084 US3: `rerollRoll` — spend something on a sheet to roll one of
//! your own d20 tests again (contracts/graphql-rolls-facets.md).
//!
//! The host refuses in the contract's order ([`may_reroll`]); the pack says
//! whether the sheet can pay and what the reroll changes. Then one
//! transaction locks the roll and the sheet, writes the sheet the pack
//! returned, replays the dice with only that change, records the new roll
//! beside the old one and judges it. Either all of it lands or none of it
//! does, and the unique index on `reroll_of` keeps a roll to one
//! replacement however many ask at once.

use async_graphql::{Context, Error, Result as GraphQLResult};
use chrono::{DateTime, Utc};
use rand::SeedableRng;
use sqlx::{Connection as _, PgConnection};
use uuid::Uuid;

use crate::combat::attack::FightRefusal;
use crate::combat::attack_reroll::reroll_attack_pg;
use crate::graphql::queries::roll::{RollContext, usernames_pg, viewer_in_world_pg};
use crate::graphql::types::WorldRoll;
use crate::graphql::{app_state, authenticated_user};
use crate::models::{NewRollRecord, RollRecord};
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::rolls::facets::{RollMeta, facets_for};
use crate::rolls::reroll::{
    ALREADY_REROLLED, NOT_A_D20_TEST, ONLY_MAKER, Standing, attack_hit_pg, chain_of_pg,
    load_sheet_pg, may_act_pg, may_reroll, reroll_input, rerolled_by_pg, spend_label, spent_in,
};
use crate::rolls::visibility::Visibility;
use crate::state::AppState;
use crate::world_events::{
    EVENT_CODE_ACTOR_SHEET_CHANGED, EVENT_CODE_ROLL_MADE, record_world_event_pg, roll_event_payload,
};
use crate::world_system_settings::{self, system_of_world_pg};
use thunderforge_canvas_core::roll_facets::{RerollEdit, RollKind};
use thunderforge_canvas_core::system_contribution::contribution_for;
use thunderforge_dice::{PlaceholderBindings, ResolutionKind, RollResolution};
use thunderforge_dice::{Recorded, ReplayEdit, lowest_die, replay};

/// What to reroll, and with what.
#[derive(Debug, Clone)]
pub struct RerollRequest {
    pub world_id: Uuid,
    pub roll_id: Uuid,
    pub spend: String,
}

/// Why nothing was written.
enum Refused {
    /// In words for the caller.
    Said(String),
    Database,
}

/// The unique index that keeps a roll to one replacement.
const ONE_REROLL_PER_ROLL: &str = "world_roll_records_reroll_of_key";

impl From<sqlx::Error> for Refused {
    fn from(error: sqlx::Error) -> Self {
        match crate::db::Failure::of(&error) {
            // Someone else's reroll of the same roll landed first.
            crate::db::Failure::Unique(Some(constraint)) if constraint == ONE_REROLL_PER_ROLL => {
                Refused::Said(ALREADY_REROLLED.to_string())
            }
            _ => Refused::Database,
        }
    }
}

impl From<Refused> for Error {
    fn from(refused: Refused) -> Self {
        match refused {
            Refused::Said(sentence) => Error::new(sentence),
            Refused::Database => Error::new("Failed to reroll the roll"),
        }
    }
}

fn said(sentence: impl Into<String>) -> Refused {
    Refused::Said(sentence.into())
}

/// Testable core of `RerollMutation::reroll_roll`. `now` is the clock the
/// window is judged by.
pub async fn reroll_roll_impl<R: rand::Rng>(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    request: RerollRequest,
    rng: &mut R,
    now: DateTime<Utc>,
) -> GraphQLResult<WorldRoll> {
    // Drawn from here, so the reroll holds an RNG of its own.
    let mut rng = rand::rngs::StdRng::from_rng(rng);
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let systems_dir = &state.directories.systems_dir;
    let RerollRequest {
        world_id,
        roll_id,
        spend,
    } = request;
    let viewer = viewer_in_world_pg(&mut conn, user_id, is_admin, world_id).await?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let system_id = system_of_world_pg(&mut conn, world_id)
        .await
        .map_err(|_| Error::new("World not found"))?
        .unwrap_or_default();
    let row = {
        let mut tx = conn.begin().await.map_err(Refused::from)?;
        let row = reroll_in_transaction(
            &mut tx,
            systems_dir,
            &system_id,
            user_id,
            is_admin,
            world_id,
            roll_id,
            &spend,
            now,
            &mut rng,
        )
        .await?;
        tx.commit().await.map_err(Refused::from)?;
        row
    };
    let mut ids = vec![row.triggered_by];
    ids.extend(row.revealed_by);
    let names = usernames_pg(&mut conn, &ids)
        .await
        .map_err(|_| Error::new("Failed to load names"))?;
    let mut context = RollContext::load_pg(&mut conn, world_id, &[row.id])
        .await
        .map_err(|_| Error::new("Failed to load the roll"))?;
    context
        .offer_pg(&mut conn, systems_dir, viewer, std::slice::from_ref(&row))
        .await
        .map_err(|_| Error::new("Failed to load the roll"))?;
    let roller = names.get(&row.triggered_by).cloned().unwrap_or_default();
    let links = context.links(row.id);
    Ok(WorldRoll::from_row(row, roller, None, links))
}

/// The host's refusals and the reroll, inside the transaction that locks the
/// roll and then the sheet.
#[allow(clippy::too_many_arguments)]
async fn reroll_in_transaction(
    conn: &mut PgConnection,
    systems_dir: &str,
    system_id: &str,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    roll_id: Uuid,
    spend: &str,
    now: DateTime<Utc>,
    rng: &mut rand::rngs::StdRng,
) -> Result<RollRecord, Refused> {
    let row = sqlx::query_as!(
        RollRecord,
        r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                  result_value, created_at, outcome, visibility, label, revealed_at,
                  revealed_by, actor_id, roll_kind, check_id,
                  facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                  speaker_token_id, speaker_label
           FROM world_roll_records WHERE id = $1 AND world_id = $2 LIMIT 1
           FOR UPDATE"#,
        roll_id,
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| said(ONLY_MAKER))?;
    // Spec 088 FR-043: a roll the GM cleared from the feed is past
    // spending on, whatever the window says.
    let cleared_at = crate::graphql::queries::roll::rolls_cleared_at_pg(conn, world_id).await?;
    if crate::rolls::visibility::cleared(row.created_at, cleared_at) {
        return Err(said(crate::graphql::mutations_roll::ROLL_WAS_CLEARED));
    }
    let acts = match row.actor_id {
        Some(actor_id) => may_act_pg(conn, user_id, is_admin, world_id, actor_id).await?,
        None => false,
    };
    let chain = chain_of_pg(conn, &row).await?;
    let spent = spent_in(&chain);
    let rerolled = rerolled_by_pg(conn, row.id).await?;
    let hit = row.roll_kind.as_deref() == Some("to_hit") && attack_hit_pg(conn, row.id).await?;
    let standing = Standing {
        row: &row,
        rerolled_by: rerolled,
        may_act: acts,
        spent: &spent,
        hit,
    };
    let label = spend_label(system_id, spend);
    let kind = may_reroll(user_id, &standing, spend, &label, now).map_err(said)?;
    let actor_id = row.actor_id.ok_or_else(|| said(ONLY_MAKER))?;
    reroll_d20(
        conn,
        systems_dir,
        system_id,
        user_id,
        &row,
        actor_id,
        spend,
        kind,
        rng,
    )
    .await
}

/// Everything after the host's refusals, on the transaction's connection:
/// the pack's plan, the sheet it pays from, the replayed dice, the record
/// and the events. A to-hit then re-judges its attack (research R7).
#[allow(clippy::too_many_arguments)]
async fn reroll_d20(
    conn: &mut PgConnection,
    systems_dir: &str,
    system_id: &str,
    user_id: Uuid,
    row: &RollRecord,
    actor_id: Uuid,
    spend: &str,
    kind: RollKind,
    rng: &mut rand::rngs::StdRng,
) -> Result<RollRecord, Refused> {
    let world_id = row.world_id;
    // The sheet is locked after the roll, always in that order.
    sqlx::query_scalar!(
        "SELECT id FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1 FOR UPDATE",
        actor_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    let sheet = load_sheet_pg(conn, systems_dir, world_id, system_id, actor_id).await?;
    let system = facets_for(system_id)
        .ok_or_else(|| said(format!("This system has no reroll called \"{spend}\".")))?;
    let facets = row.facet_ids();
    let plan = (system.reroll)(&reroll_input(spend, kind, row, &facets, &sheet)).map_err(said)?;

    crate::systems::validate_actor_system_data(system_id, "trait_data", &plan.trait_data)
        .map_err(said)?;
    sqlx::query!(
        "UPDATE world_actor_system_data SET trait_data = $2, updated_by = $3, updated_at = $4
         WHERE actor_id = $1",
        actor_id,
        plan.trait_data.clone(),
        user_id,
        Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await?;
    record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_ACTOR_SHEET_CHANGED,
        Some(serde_json::json!({
            "action": "changed",
            "actorId": actor_id,
            "dataType": "trait_data",
        })),
        user_id,
    )
    .await
    .map_err(|_| Refused::Database)?;

    let replayed = replay_with(row, &plan.edit, rng)?;
    let outcome = judge(conn, systems_dir, system_id, row, &replayed).await?;
    let (result_kind, result_value) = match replayed.kind {
        ResolutionKind::Total(value) => ("total", value),
        ResolutionKind::SuccessCount(count) => ("success_count", count as f64),
    };
    let detail =
        serde_json::to_value(&replayed).map_err(|_| said("Failed to serialize roll detail"))?;
    let mut record = NewRollRecord {
        bindings: row.bindings.clone(),
        visibility: row.visibility.clone(),
        label: row.label.clone(),
        outcome,
        ..NewRollRecord::plain(
            world_id,
            user_id,
            replayed.formula.clone(),
            detail,
            result_kind,
            result_value,
        )
    };
    let mut with_spend = facets;
    with_spend.push(spend.to_string());
    RollMeta {
        actor_id: Some(actor_id),
        roll_kind: Some(kind),
        check_id: row.check_id.clone(),
        facets: with_spend,
        reroll_of: Some(row.id),
        reroll_spent: Some(spend.to_string()),
        ..RollMeta::default()
    }
    .write_to(&mut record);
    let new_row = insert_roll(conn, &record).await?;
    record_world_event_pg(
        conn,
        world_id,
        EVENT_CODE_ROLL_MADE,
        Some(roll_event_payload(
            new_row.id,
            Visibility::parse(&new_row.visibility),
        )),
        user_id,
    )
    .await
    .map_err(|_| Refused::Database)?;
    if kind == RollKind::ToHit {
        let attack = reroll_attack_pg(conn, systems_dir, user_id, row.id, &new_row, rng)
            .await
            .map_err(|refusal| match refusal {
                FightRefusal::Failed(_) => Refused::Database,
                other => said(other.message()),
            })?;
        tracing::info!(
            attack_id = %attack.attack_id,
            outcome = %attack.outcome,
            offer_id = ?attack.offer_id,
            "an attack was rerolled"
        );
    }
    Ok(new_row)
}

/// Write the replacement roll, answering it whole.
async fn insert_roll(
    conn: &mut PgConnection,
    record: &NewRollRecord,
) -> Result<RollRecord, sqlx::Error> {
    sqlx::query_as!(
        RollRecord,
        r#"INSERT INTO world_roll_records
               (world_id, triggered_by, formula, bindings, detail, result_kind, result_value,
                outcome, visibility, label, actor_id, roll_kind, check_id, facets, reroll_of,
                reroll_spent, speaker_token_id, speaker_label)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                   $18)
           RETURNING id, world_id, triggered_by, formula, bindings, detail, result_kind,
                     result_value, created_at, outcome, visibility, label, revealed_at,
                     revealed_by, actor_id, roll_kind, check_id,
                     facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                     speaker_token_id, speaker_label"#,
        record.world_id,
        record.triggered_by,
        record.formula,
        record.bindings,
        record.detail,
        record.result_kind,
        record.result_value,
        record.outcome,
        record.visibility,
        record.label,
        record.actor_id,
        record.roll_kind,
        record.check_id,
        &record.facets as &[Option<String>],
        record.reroll_of,
        record.reroll_spent,
        record.speaker_token_id,
        record.speaker_label,
    )
    .fetch_one(&mut *conn)
    .await
}

/// The recorded roll again, with only the pack's change.
fn replay_with(
    row: &RollRecord,
    edit: &RerollEdit,
    rng: &mut rand::rngs::StdRng,
) -> Result<RollResolution, Refused> {
    let unreadable = || said("This roll can no longer be replayed.");
    let resolution: RollResolution =
        serde_json::from_value(row.detail.clone()).map_err(|_| unreadable())?;
    let bindings: PlaceholderBindings = match &row.bindings {
        Some(value) => serde_json::from_value(value.clone()).map_err(|_| unreadable())?,
        None => PlaceholderBindings::default(),
    };
    let recorded = Recorded {
        formula: &row.formula,
        bindings: &bindings,
        resolution: &resolution,
    };
    match edit {
        RerollEdit::RerollLowest { sides } => {
            let die = lowest_die(&resolution, *sides).ok_or_else(|| said(NOT_A_D20_TEST))?;
            replay(recorded, None, ReplayEdit::RerollDie(die), rng)
        }
        RerollEdit::Reshape { formula } => replay(recorded, Some(formula), ReplayEdit::None, rng),
    }
    .map_err(|_| unreadable())
}

/// The check judged again by its system's adjudicator, if it has one.
async fn judge(
    conn: &mut PgConnection,
    systems_dir: &str,
    system_id: &str,
    row: &RollRecord,
    replayed: &RollResolution,
) -> Result<Option<serde_json::Value>, Refused> {
    let (Some(adjudicate), Some(check_id)) = (
        contribution_for(system_id).and_then(|pack| pack.adjudicate),
        row.check_id.as_deref(),
    ) else {
        return Ok(None);
    };
    let declarations = world_system_settings::declarations_for_system(systems_dir, system_id);
    let outcome = crate::graphql::mutations_roll_check::judge_check_pg(
        conn,
        adjudicate,
        row.world_id,
        system_id,
        declarations,
        check_id,
        replayed,
    )
    .await
    .map_err(said)?;
    Ok(outcome.and_then(|outcome| serde_json::to_value(outcome).ok()))
}

#[derive(Default)]
pub struct RerollMutation;

#[async_graphql::Object]
impl RerollMutation {
    /// Spec 084: spend a resource to reroll one of your own d20 tests.
    /// Gated by a pause.
    async fn reroll_roll(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        roll_id: Uuid,
        spend: String,
    ) -> GraphQLResult<WorldRoll> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        // A fresh CSPRNG per call, as `rollDice` draws (research.md §3).
        let mut rng = rand::rngs::StdRng::from_rng(&mut rand::rng());
        reroll_roll_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            RerollRequest {
                world_id,
                roll_id,
                spend,
            },
            &mut rng,
            Utc::now(),
        )
        .await
    }
}

#[cfg(test)]
#[path = "mutations_reroll_tests.rs"]
mod tests;
