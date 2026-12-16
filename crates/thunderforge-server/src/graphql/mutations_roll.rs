//! Spec 014: `rollDice` — the sole way to produce an authoritative dice
//! result. See `specs/014-dice-rolling-engine/contracts/graphql-roll.md`.
//!
//! World-membership is verified BEFORE resolving (never after), a real
//! OS-backed RNG is constructed fresh per call, and `RollDiceInput` has
//! no field that could express a pre-computed result — client-supplied
//! outcomes are structurally impossible, not just policy-rejected
//! (FR-001/FR-002).

use std::collections::HashMap;

use async_graphql::{Context, Error, InputObject, Result as GraphQLResult};
use diesel::prelude::*;
use rand::SeedableRng;
use uuid::Uuid;

use crate::auth::world_membership::{actor_in_world, is_dm_of_world, require_world_member};
use crate::graphql::queries::roll::{RollContext, usernames_pg, viewer_in_world_pg};
use crate::graphql::speaker::{resolve_speaker, resolve_speaker_pg};
use crate::graphql::types::{GraphQLRollResolution, RollVisibility, WorldRoll};
use crate::graphql::{app_state, authenticated_user};
use crate::models::{NewRollRecord, RollRecord};
use crate::play_pause::gate::{refuse_if_paused, refuse_if_paused_pg};
use crate::rolls::facets::RollMeta;
use crate::rolls::visibility::{Visibility, may_roll};
use crate::schema::world_roll_records;
use crate::state::AppState;
use crate::world_events::{
    EVENT_CODE_ROLL_MADE, EVENT_CODE_ROLL_REVEALED, EVENT_CODE_ROLLS_CLEARED, record_world_event,
    record_world_event_pg, roll_event_payload,
};
use thunderforge_canvas_core::system_contribution::RollOutcome;
use thunderforge_dice::{DiceFormula, FormulaError, ResolutionKind, RollResolution};

#[derive(InputObject, Debug, Clone)]
pub struct PlaceholderBindingInput {
    pub name: String,
    pub value: f64,
}

#[derive(InputObject, Debug, Clone)]
pub struct RollDiceInput {
    pub world_id: Uuid,
    pub formula: String,
    pub bindings: Option<Vec<PlaceholderBindingInput>>,
    /// Spec 081: who sees it. `EVERYONE` when not given; `GM_EYES` is a
    /// player's, `GM_ONLY` the GM's (FR-007).
    pub visibility: Option<RollVisibility>,
    /// Spec 081: what it was for, at most 80 characters.
    pub label: Option<String>,
    /// Spec 103: the token the roll is made as; the roller's own, or any
    /// token for the GM.
    pub speaker_token_id: Option<Uuid>,
}

/// Spec 081: the longest label a roll keeps.
pub const MAX_ROLL_LABEL: usize = 80;

/// A label as stored: trimmed, empty as none, refused when too long.
fn roll_label(label: Option<String>) -> GraphQLResult<Option<String>> {
    let Some(label) = label
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
    else {
        return Ok(None);
    };
    if label.chars().count() > MAX_ROLL_LABEL {
        return Err(Error::new("A roll's label is at most 80 characters"));
    }
    Ok(Some(label))
}

fn formula_error_message(err: &FormulaError) -> String {
    format!("Roll rejected: {err}")
}

/// Testable core of `RollMutation::roll_dice`. Verifies world membership,
/// resolves server-side with `rng` (the real OS-backed RNG in production;
/// a scripted RNG in tests), and — only on success — persists a
/// `world_roll_records` row (data-model.md). A failed resolution never
/// rolls a die or writes a row (FR-011).
pub async fn roll_dice_impl<R: rand::Rng>(
    state: &AppState,
    user_id: Uuid,
    input: RollDiceInput,
    rng: &mut R,
) -> GraphQLResult<GraphQLRollResolution> {
    roll_and_settle_pg(state, user_id, input, RollMeta::default(), rng, |_, _| {
        Box::pin(async { Ok((None, ())) })
    })
    .await
    .map(|(resolution, ())| resolution)
}

/// Why a settled roll left nothing behind.
enum Unsettled {
    /// The settle step refused, in words for the caller.
    Refused(String),
    Database,
}

impl From<diesel::result::Error> for Unsettled {
    fn from(_: diesel::result::Error) -> Self {
        Unsettled::Database
    }
}

impl From<sqlx::Error> for Unsettled {
    fn from(_: sqlx::Error) -> Self {
        Unsettled::Database
    }
}

/// `roll_dice_impl`, with what follows from the roll decided in the same
/// transaction as its record (spec 067 FR-032).
///
/// `settle` sees the resolved roll and answers with how it came out — what a
/// system's adjudicator returned, or `None` — and anything of its own the
/// caller wants back. It runs on the connection the record is written on, so
/// a consequence it writes (experience for a failed roll) and the record that
/// justifies it both land or neither does. If it refuses, no row is written
/// and the refusal is the caller's error.
///
/// The dice are still rolled here and nowhere else: `settle` is handed the
/// result and has no way to change it.
pub async fn roll_and_settle<R, T, F>(
    state: &AppState,
    user_id: Uuid,
    input: RollDiceInput,
    meta: RollMeta,
    rng: &mut R,
    settle: F,
) -> GraphQLResult<(GraphQLRollResolution, T)>
where
    R: rand::Rng,
    T: Send + 'static,
    F: FnOnce(&mut PgConnection, &RollResolution) -> Result<(Option<RollOutcome>, T), String>
        + Send
        + 'static,
{
    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let world_id = input.world_id;
    let visibility: Visibility = input.visibility.unwrap_or(RollVisibility::Everyone).into();
    let label = roll_label(input.label)?;
    let speaker_token_id = input.speaker_token_id;
    let speaker = tokio::task::spawn_blocking(move || -> GraphQLResult<_> {
        require_world_member(&mut conn, user_id, world_id)
            .map_err(|_| Error::new("You must be a member of this world to roll dice"))?;
        refuse_if_paused(&mut conn, world_id)?;
        // FR-007: an admin who does not run the world rolls as a player.
        let is_gm = actor_in_world(&mut conn, user_id, false, world_id).runs_the_world();
        may_roll(visibility, is_gm).map_err(Error::new)?;
        speaker_token_id
            .map(|token| resolve_speaker(&mut conn, world_id, None, user_id, false, token))
            .transpose()
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))??;

    let formula =
        DiceFormula::parse(&input.formula).map_err(|e| Error::new(formula_error_message(&e)))?;

    let mut bindings = HashMap::new();
    for binding in input.bindings.into_iter().flatten() {
        bindings.insert(binding.name, binding.value);
    }

    let resolution = thunderforge_dice::resolve(&formula, &bindings, rng)
        .map_err(|e| Error::new(formula_error_message(&e)))?;

    let (result_kind, result_value) = match resolution.kind {
        ResolutionKind::Total(v) => ("total", v),
        ResolutionKind::SuccessCount(n) => ("success_count", n as f64),
    };

    let detail = serde_json::to_value(&resolution)
        .map_err(|_| Error::new("Failed to serialize roll detail"))?;
    let bindings_json = if bindings.is_empty() {
        None
    } else {
        serde_json::to_value(&bindings).ok()
    };

    let mut new_record = NewRollRecord {
        bindings: bindings_json,
        visibility: visibility.as_str().to_string(),
        label,
        ..NewRollRecord::plain(
            input.world_id,
            user_id,
            resolution.formula.clone(),
            detail,
            result_kind,
            result_value,
        )
    };
    meta.write_to(&mut new_record);
    (new_record.speaker_token_id, new_record.speaker_label) = speaker.unzip();

    let mut conn = state
        .db_pool
        .get()
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let (resolution, outcome, settled) = tokio::task::spawn_blocking(move || {
        conn.transaction::<_, Unsettled, _>(|conn| {
            let (outcome, settled) = settle(conn, &resolution).map_err(Unsettled::Refused)?;
            new_record.outcome = outcome
                .as_ref()
                .and_then(|outcome| serde_json::to_value(outcome).ok());
            let roll_id = diesel::insert_into(world_roll_records::table)
                .values(&new_record)
                .returning(world_roll_records::id)
                .get_result::<Uuid>(conn)?;
            // Spec 081 FR-001: the table hears of it in the same transaction,
            // by id and visibility only (FR-002).
            record_world_event(
                conn,
                world_id,
                EVENT_CODE_ROLL_MADE,
                Some(roll_event_payload(roll_id, visibility)),
                user_id,
            )
            .map_err(|_| Unsettled::Database)?;
            Ok((resolution, outcome, settled))
        })
    })
    .await
    .map_err(|_| Error::new("Failed to spawn blocking task"))?
    .map_err(|unsettled| match unsettled {
        Unsettled::Refused(why) => Error::new(why),
        Unsettled::Database => Error::new("Failed to record roll"),
    })?;

    Ok((
        GraphQLRollResolution {
            outcome: outcome.as_ref().map(Into::into),
            ..GraphQLRollResolution::from(&resolution)
        },
        settled,
    ))
}

/// What [`roll_and_settle_pg`]'s settle step returns: a future borrowing the
/// connection the record is written on.
pub type SettleFuture<'c, T> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<(Option<RollOutcome>, T), String>> + Send + 'c>,
>;

/// [`roll_and_settle`] through sqlx (spec 109): the same checks, the same
/// roll and the same transaction, with `settle` run on the transaction's
/// connection. The Diesel version stays for the Roll for Shoes pack, which
/// settles on a Diesel connection, until it converts.
pub async fn roll_and_settle_pg<R, T, F>(
    state: &AppState,
    user_id: Uuid,
    input: RollDiceInput,
    meta: RollMeta,
    rng: &mut R,
    settle: F,
) -> GraphQLResult<(GraphQLRollResolution, T)>
where
    R: rand::Rng,
    T: Send + 'static,
    F: for<'c> FnOnce(&'c mut sqlx::PgConnection, &'c RollResolution) -> SettleFuture<'c, T>
        + Send
        + 'static,
{
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;

    let world_id = input.world_id;
    let visibility: Visibility = input.visibility.unwrap_or(RollVisibility::Everyone).into();
    let label = roll_label(input.label)?;
    let speaker_token_id = input.speaker_token_id;
    crate::world::twins::require_world_member(&mut conn, user_id, world_id)
        .await
        .map_err(|_| Error::new("You must be a member of this world to roll dice"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    // FR-007: an admin who does not run the world rolls as a player.
    let is_gm = crate::world::twins::actor_in_world(&mut conn, user_id, false, world_id)
        .await
        .runs_the_world();
    may_roll(visibility, is_gm).map_err(Error::new)?;
    let speaker = match speaker_token_id {
        Some(token) => {
            Some(resolve_speaker_pg(&mut conn, world_id, None, user_id, false, token).await?)
        }
        None => None,
    };

    let formula =
        DiceFormula::parse(&input.formula).map_err(|e| Error::new(formula_error_message(&e)))?;

    let mut bindings = HashMap::new();
    for binding in input.bindings.into_iter().flatten() {
        bindings.insert(binding.name, binding.value);
    }

    let resolution = thunderforge_dice::resolve(&formula, &bindings, rng)
        .map_err(|e| Error::new(formula_error_message(&e)))?;

    let (result_kind, result_value) = match resolution.kind {
        ResolutionKind::Total(v) => ("total", v),
        ResolutionKind::SuccessCount(n) => ("success_count", n as f64),
    };

    let detail = serde_json::to_value(&resolution)
        .map_err(|_| Error::new("Failed to serialize roll detail"))?;
    let bindings_json = if bindings.is_empty() {
        None
    } else {
        serde_json::to_value(&bindings).ok()
    };

    let mut new_record = NewRollRecord {
        bindings: bindings_json,
        visibility: visibility.as_str().to_string(),
        label,
        ..NewRollRecord::plain(
            input.world_id,
            user_id,
            resolution.formula.clone(),
            detail,
            result_kind,
            result_value,
        )
    };
    meta.write_to(&mut new_record);
    (new_record.speaker_token_id, new_record.speaker_label) = speaker.unzip();

    let settled: Result<_, Unsettled> = async {
        use sqlx::Connection as _;
        let mut tx = conn.begin().await?;
        let (outcome, settled) = settle(&mut *tx, &resolution)
            .await
            .map_err(Unsettled::Refused)?;
        new_record.outcome = outcome
            .as_ref()
            .and_then(|outcome| serde_json::to_value(outcome).ok());
        let roll_id = insert_roll_record(&mut tx, &new_record).await?;
        // Spec 081 FR-001: the table hears of it in the same transaction,
        // by id and visibility only (FR-002).
        record_world_event_pg(
            &mut tx,
            world_id,
            EVENT_CODE_ROLL_MADE,
            Some(roll_event_payload(roll_id, visibility)),
            user_id,
        )
        .await
        .map_err(|_| Unsettled::Database)?;
        tx.commit().await?;
        Ok((outcome, settled))
    }
    .await;
    let (outcome, settled) = settled.map_err(|unsettled| match unsettled {
        Unsettled::Refused(why) => Error::new(why),
        Unsettled::Database => Error::new("Failed to record roll"),
    })?;

    Ok((
        GraphQLRollResolution {
            outcome: outcome.as_ref().map(Into::into),
            ..GraphQLRollResolution::from(&resolution)
        },
        settled,
    ))
}

/// Write one roll record, answering its id.
async fn insert_roll_record(
    conn: &mut sqlx::PgConnection,
    record: &NewRollRecord,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO world_roll_records
             (world_id, triggered_by, formula, bindings, detail, result_kind, result_value,
              outcome, visibility, label, actor_id, roll_kind, check_id, facets, reroll_of,
              reroll_spent, speaker_token_id, speaker_label)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
         RETURNING id",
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

/// A resolved roll as an adjudicator is shown it: the dice that counted, in
/// the order rolled, and what the formula came to.
pub fn kept_dice(resolution: &RollResolution) -> Vec<i64> {
    resolution
        .dice
        .iter()
        .filter(|die| die.kept)
        .map(|die| die.final_value)
        .collect()
}

/// What the formula came to, a total or a success count alike.
pub fn roll_value(resolution: &RollResolution) -> f64 {
    match resolution.kind {
        ResolutionKind::Total(value) => value,
        ResolutionKind::SuccessCount(count) => count as f64,
    }
}

/// Spec 081: `revealRoll`. The GM (or an admin) shows a hidden roll to the
/// table: who and when are recorded, the dice are not touched (FR-011), and
/// every member is told to fetch it again. A roll already public answers as
/// it is and records nothing (FR-010).
pub async fn reveal_roll_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    roll_id: Uuid,
) -> GraphQLResult<WorldRoll> {
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Only the GM can reveal a roll"));
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let systems_dir = &state.directories.systems_dir;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let row = {
        use sqlx::Connection as _;
        let mut tx = conn.begin().await?;
        let row = sqlx::query_as!(
            RollRecord,
            r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                  result_value, created_at, outcome, visibility, label, revealed_at,
                  revealed_by, actor_id, roll_kind, check_id,
                  facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                  speaker_token_id, speaker_label
               FROM world_roll_records WHERE id = $1 AND world_id = $2
               LIMIT 1 FOR UPDATE"#,
            roll_id,
            world_id,
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| Error::new("Failed to load the roll"))?
        .ok_or_else(|| Error::new("Roll not found"))?;
        let cleared_at = crate::graphql::queries::roll::rolls_cleared_at_pg(&mut tx, world_id)
            .await
            .map_err(|_| Error::new("Failed to load the roll"))?;
        if crate::rolls::visibility::cleared(row.created_at, cleared_at) {
            return Err(Error::new(ROLL_WAS_CLEARED));
        }
        // Spec 084: a roll and its rerolls are revealed together, each
        // with its own event, so no one sees half of what happened.
        let chain = crate::rolls::reroll::whole_chain(&mut tx, &row)
            .await
            .map_err(|_| Error::new("Failed to load the roll"))?;
        let mut asked = row;
        for roll in chain {
            let visibility = Visibility::parse(&roll.visibility);
            if visibility == Visibility::Everyone || roll.revealed_at.is_some() {
                continue;
            }
            let revealed = sqlx::query_as!(
                RollRecord,
                r#"UPDATE world_roll_records SET revealed_at = $2, revealed_by = $3
                   WHERE id = $1
                   RETURNING id, world_id, triggered_by, formula, bindings, detail, result_kind,
                  result_value, created_at, outcome, visibility, label, revealed_at,
                  revealed_by, actor_id, roll_kind, check_id,
                  facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                  speaker_token_id, speaker_label"#,
                roll.id,
                chrono::Utc::now(),
                user_id,
            )
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| Error::new("Failed to reveal the roll"))?;
            record_world_event_pg(
                &mut tx,
                world_id,
                EVENT_CODE_ROLL_REVEALED,
                Some(roll_event_payload(roll.id, visibility)),
                user_id,
            )
            .await?;
            if revealed.id == roll_id {
                asked = revealed;
            }
        }
        tx.commit().await?;
        asked
    };
    // The revealer may see it whole; asked anyway, so a reveal answers
    // through the same rule as every other read.
    let viewer = viewer_in_world_pg(&mut conn, user_id, is_admin, world_id).await?;
    let mut ids = vec![row.triggered_by];
    ids.extend(row.revealed_by);
    let names = usernames_pg(&mut conn, &ids)
        .await
        .map_err(|_| Error::new("Failed to load names"))?;
    let roller = names.get(&row.triggered_by).cloned().unwrap_or_default();
    let revealer = row.revealed_by.and_then(|id| names.get(&id).cloned());
    let mut context = RollContext::load_pg(&mut conn, world_id, &[row.id])
        .await
        .map_err(|_| Error::new("Failed to load the roll"))?;
    context
        .offer_pg(&mut conn, systems_dir, viewer, std::slice::from_ref(&row))
        .await
        .map_err(|_| Error::new("Failed to load the roll"))?;
    let links = context.links(row.id);
    Ok(WorldRoll::from_row(row, roller, revealer, links))
}

/// Spec 088: what `clearWorldRolls` answers, the time every client drops its
/// feed's entries at or before.
#[derive(async_graphql::SimpleObject, Debug, Clone)]
pub struct ClearRollsResult {
    pub cleared_at: chrono::DateTime<chrono::Utc>,
}

/// The one refusal a cleared roll gets from a write (FR-043).
pub const ROLL_WAS_CLEARED: &str = "That roll was cleared.";

/// Spec 088 FR-040: `clearWorldRolls`. Those who run the world, and site
/// admins, empty the feed for everyone. Nothing is deleted (FR-041): the
/// world remembers when, and every read of a roll leaves out what came
/// before (`rolls::visibility::cleared`).
pub async fn clear_world_rolls_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<ClearRollsResult> {
    // Asked on every request, so a GM demoted a moment ago is refused.
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new("Only the GM can clear the rolls."));
    }
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    refuse_if_paused_pg(&mut conn, world_id).await?;
    let result: GraphQLResult<ClearRollsResult> = async {
        use sqlx::Connection as _;
        let mut tx = conn.begin().await?;
        // The transaction's own time, so the clear and its event agree.
        let cleared_at = sqlx::query_scalar!(
            "UPDATE worlds SET rolls_cleared_at = now() WHERE id = $1 RETURNING rolls_cleared_at",
            world_id
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| Error::new("Failed to clear the rolls"))?
        .flatten()
        .ok_or_else(|| Error::new("World not found"))?;
        record_world_event_pg(
            &mut tx,
            world_id,
            EVENT_CODE_ROLLS_CLEARED,
            Some(serde_json::json!({ "clearedAt": cleared_at.to_rfc3339() })),
            user_id,
        )
        .await?;
        tx.commit().await?;
        Ok(ClearRollsResult { cleared_at })
    }
    .await;
    result.inspect(|_| crate::telemetry::first_session::record_rolls_cleared())
}

#[derive(Default)]
pub struct RollMutation;

#[async_graphql::Object]
impl RollMutation {
    async fn roll_dice(
        &self,
        ctx: &Context<'_>,
        input: RollDiceInput,
    ) -> GraphQLResult<GraphQLRollResolution> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        // `StdRng`, freshly seeded from the OS-entropy-backed thread RNG
        // — the one and only place in the whole system a "real" roll is
        // produced (research.md §3). `ThreadRng` itself isn't `Send`
        // (thread-local `Rc`), so it can't be held across this async
        // resolver's `.await`; `StdRng` is a self-contained CSPRNG with
        // no such restriction.
        let mut rng = rand::rngs::StdRng::from_rng(&mut rand::rng());
        roll_dice_impl(state, auth_user.user_id, input, &mut rng).await
    }

    /// Spec 088: empty the roll feed for everyone. GM or admin. The rolls
    /// are kept in the world's record.
    async fn clear_world_rolls(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<ClearRollsResult> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        clear_world_rolls_impl(state, auth_user.user_id, auth_user.is_admin, world_id).await
    }

    /// Spec 081: show a hidden roll to the table. GM or admin; idempotent.
    async fn reveal_roll(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        roll_id: Uuid,
    ) -> GraphQLResult<WorldRoll> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        reveal_roll_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            roll_id,
        )
        .await
    }
}

#[cfg(test)]
#[path = "mutations_roll_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mutations_roll_speaker_tests.rs"]
mod speaker_tests;
