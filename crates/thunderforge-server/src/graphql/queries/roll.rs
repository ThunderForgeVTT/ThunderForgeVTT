//! Spec 014: `worldRollRecords` (DM-only roll history, FR-014) and
//! `validateDiceFormula` (pure parse-only check, any caller); spec 081's
//! `worldRoll` and `worldRolls`, the table's own view of its rolls. See
//! `specs/014-dice-rolling-engine/contracts/graphql-roll.md`.

use async_graphql::{Context, Error, Result as GraphQLResult};
use diesel::prelude::*;
use uuid::Uuid;

use std::collections::HashMap;

use crate::auth::world_membership::{actor_in_world, is_dm_of_world, require_world_member};
use crate::graphql::speaker::{readable_speakers, readable_speakers_pg, speaker_label};
use crate::graphql::types::{GraphQLRollRecord, MaskedRoll, RollLinks, WorldRoll, WorldRollEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::models::RollRecord;
use crate::rolls::reroll::{offers_from_db, offers_from_db_pg};
use crate::rolls::visibility::{RollFacts, RollView, Viewer, Visibility, view_of};
use crate::schema::{users, world_roll_records};
use crate::state::AppState;
use crate::world_system_settings::system_of_world;
use thunderforge_dice::DiceFormula;

const DEFAULT_ROLL_RECORD_LIMIT: i64 = 50;

/// When the GM last cleared this world's rolls, if ever (spec 088 FR-040).
/// Every read of a roll asks it first: a roll made at or before it reaches
/// no one, the GM included (`rolls::visibility::cleared`).
pub fn rolls_cleared_at(
    conn: &mut PgConnection,
    world_id: Uuid,
) -> QueryResult<Option<chrono::DateTime<chrono::Utc>>> {
    use crate::schema::worlds;
    Ok(worlds::table
        .find(world_id)
        .select(worlds::rolls_cleared_at)
        .first::<Option<chrono::DateTime<chrono::Utc>>>(conn)
        .optional()?
        .flatten())
}

/// Whether a roll event recorded at `recorded_at` falls under the world's
/// last clear (spec 088 FR-042). A database that cannot answer withholds
/// nothing: the clear is a convenience, not a secret, and a lost roll event is
/// a stale feed.
pub async fn roll_event_cleared(
    state: &AppState,
    world_id: Uuid,
    recorded_at: chrono::NaiveDateTime,
) -> bool {
    let Ok(mut conn) = crate::db::acquire(&state.pg).await else {
        return false;
    };
    rolls_cleared_at_pg(&mut conn, world_id)
        .await
        .ok()
        .is_some_and(|cleared_at| {
            crate::rolls::visibility::cleared(recorded_at.and_utc(), cleared_at)
        })
}

/// [`rolls_cleared_at`] through sqlx (spec 109). The Diesel version stays for
/// callers in areas not yet converted.
pub async fn rolls_cleared_at_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, sqlx::Error> {
    Ok(sqlx::query_scalar!(
        "SELECT rolls_cleared_at FROM worlds WHERE id = $1 LIMIT 1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

/// Testable core of `RollQuery::world_roll_records`. DM-only (this
/// contract's stated floor — contracts/graphql-roll.md), newest first.
pub async fn world_roll_records_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    limit: Option<i32>,
) -> GraphQLResult<Vec<GraphQLRollRecord>> {
    if !is_dm_of_world(state, user_id, is_admin, world_id).await? {
        return Err(Error::new(
            "Only the DM (Owner or GM) may view roll history",
        ));
    }

    let take = limit
        .map(|n| n as i64)
        .unwrap_or(DEFAULT_ROLL_RECORD_LIMIT)
        .clamp(1, 500);

    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let records: Vec<RollRecord> = async {
        let cleared_at = rolls_cleared_at_pg(&mut conn, world_id).await?;
        sqlx::query_as!(
            RollRecord,
            r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                  result_value, created_at, outcome, visibility, label, revealed_at,
                  revealed_by, actor_id, roll_kind, check_id,
                  facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                  speaker_token_id, speaker_label
               FROM world_roll_records
               WHERE world_id = $1 AND ($2::timestamptz IS NULL OR created_at > $2)
               ORDER BY created_at DESC LIMIT $3"#,
            world_id,
            cleared_at,
            take,
        )
        .fetch_all(&mut *conn)
        .await
    }
    .await
    .map_err(|_: sqlx::Error| Error::new("Failed to load roll history"))?;

    Ok(records.into_iter().map(GraphQLRollRecord::from).collect())
}

// ============================================================================
// Spec 081: the table's view of its rolls.
// ============================================================================

const DEFAULT_FEED_LIMIT: i64 = 50;

/// Who is asking, as the visibility rule needs it. A member, or an admin who
/// may read any world; anyone else is refused.
pub fn viewer_in_world(
    conn: &mut PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<Viewer> {
    if !is_admin && require_world_member(conn, user_id, world_id).is_err() {
        return Err(Error::new("You must be a member of this world"));
    }
    Ok(Viewer {
        user_id,
        is_gm: actor_in_world(conn, user_id, false, world_id).runs_the_world(),
        is_admin,
    })
}

/// Usernames for these accounts, the name chat shows a speaker by.
pub fn usernames(conn: &mut PgConnection, ids: &[Uuid]) -> QueryResult<HashMap<Uuid, String>> {
    Ok(users::table
        .filter(users::id.eq_any(ids))
        .select((users::id, users::username))
        .load::<(Uuid, String)>(conn)?
        .into_iter()
        .collect())
}

/// [`viewer_in_world`] through sqlx.
pub async fn viewer_in_world_pg(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
) -> GraphQLResult<Viewer> {
    if !is_admin
        && crate::world::twins::require_world_member(conn, user_id, world_id)
            .await
            .is_err()
    {
        return Err(Error::new("You must be a member of this world"));
    }
    Ok(Viewer {
        user_id,
        is_gm: crate::world::twins::actor_in_world(conn, user_id, false, world_id)
            .await
            .runs_the_world(),
        is_admin,
    })
}

/// [`usernames`] through sqlx.
pub async fn usernames_pg(
    conn: &mut sqlx::PgConnection,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, sqlx::Error> {
    Ok(
        sqlx::query!("SELECT id, username FROM users WHERE id = ANY($1)", ids)
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .map(|row| (row.id, row.username))
            .collect(),
    )
}

/// Spec 084: what the rows of one world need beyond themselves to be shown
/// whole: the world's system, and which roll replaced which.
#[derive(Debug, Default)]
pub struct RollContext {
    pub system_id: String,
    pub rerolled_by: HashMap<Uuid, Uuid>,
    /// Spec 084: the spends the viewer could reroll each of their rolls by.
    pub offers: HashMap<Uuid, Vec<(String, String)>>,
    /// Spec 103: the speaker each roll was made as, as the viewer may read it.
    pub speakers: HashMap<Uuid, String>,
}

impl RollContext {
    /// One query for the system and one for every replacement of `ids`.
    pub fn load(conn: &mut PgConnection, world_id: Uuid, ids: &[Uuid]) -> QueryResult<Self> {
        let system_id = system_of_world(conn, world_id)?.unwrap_or_default();
        let rerolled_by = world_roll_records::table
            .filter(world_roll_records::reroll_of.eq_any(ids))
            .select((world_roll_records::reroll_of, world_roll_records::id))
            .load::<(Option<Uuid>, Uuid)>(conn)?
            .into_iter()
            .filter_map(|(of, by)| of.map(|of| (of, by)))
            .collect();
        Ok(RollContext {
            system_id,
            rerolled_by,
            offers: HashMap::new(),
            speakers: HashMap::new(),
        })
    }

    /// Spec 084: what `viewer` could reroll each of their own `rows` by now.
    /// Spec 103: and the speaker of each, "Someone" where the name is hidden.
    pub fn offer(
        &mut self,
        conn: &mut PgConnection,
        systems_dir: &str,
        viewer: Viewer,
        rows: &[RollRecord],
    ) -> QueryResult<()> {
        let readable = readable_speakers(
            conn,
            viewer.is_gm,
            rows.iter().map(|row| row.speaker_token_id),
        )?;
        for row in rows {
            let stored = row.speaker_label.clone();
            if let Some(label) =
                speaker_label(viewer.is_gm, &readable, row.speaker_token_id, stored)
            {
                self.speakers.insert(row.id, label);
            }
        }
        let now = chrono::Utc::now();
        for row in rows {
            let rerolled_by = self.rerolled_by.get(&row.id).copied();
            let offers = offers_from_db(
                conn,
                systems_dir,
                &self.system_id,
                viewer,
                row,
                rerolled_by,
                now,
            )?;
            if !offers.is_empty() {
                self.offers.insert(row.id, offers);
            }
        }
        Ok(())
    }

    /// [`RollContext::load`] through sqlx.
    pub async fn load_pg(
        conn: &mut sqlx::PgConnection,
        world_id: Uuid,
        ids: &[Uuid],
    ) -> Result<Self, sqlx::Error> {
        let system_id = crate::world_system_settings::system_of_world_pg(conn, world_id)
            .await?
            .unwrap_or_default();
        let rerolled_by = sqlx::query!(
            "SELECT reroll_of, id FROM world_roll_records WHERE reroll_of = ANY($1)",
            ids
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .filter_map(|row| row.reroll_of.map(|of| (of, row.id)))
        .collect();
        Ok(RollContext {
            system_id,
            rerolled_by,
            offers: HashMap::new(),
            speakers: HashMap::new(),
        })
    }

    /// [`RollContext::offer`] through sqlx.
    pub async fn offer_pg(
        &mut self,
        conn: &mut sqlx::PgConnection,
        systems_dir: &str,
        viewer: Viewer,
        rows: &[RollRecord],
    ) -> Result<(), sqlx::Error> {
        let readable = readable_speakers_pg(
            conn,
            viewer.is_gm,
            rows.iter().map(|row| row.speaker_token_id),
        )
        .await?;
        for row in rows {
            let stored = row.speaker_label.clone();
            if let Some(label) =
                speaker_label(viewer.is_gm, &readable, row.speaker_token_id, stored)
            {
                self.speakers.insert(row.id, label);
            }
        }
        let now = chrono::Utc::now();
        for row in rows {
            let rerolled_by = self.rerolled_by.get(&row.id).copied();
            let offers = offers_from_db_pg(
                conn,
                systems_dir,
                &self.system_id,
                viewer,
                row,
                rerolled_by,
                now,
            )
            .await?;
            if !offers.is_empty() {
                self.offers.insert(row.id, offers);
            }
        }
        Ok(())
    }

    pub fn links(&self, roll_id: Uuid) -> RollLinks<'_> {
        RollLinks {
            system_id: &self.system_id,
            rerolled_by: self.rerolled_by.get(&roll_id).copied(),
            offers: self.offers.get(&roll_id).map_or(&[], Vec::as_slice),
            speaker_label: self.speakers.get(&roll_id).map(String::as_str),
        }
    }
}

/// One row as this viewer may see it, or nothing (FR-003).
pub fn entry_for(
    row: RollRecord,
    viewer: Viewer,
    names: &HashMap<Uuid, String>,
    context: &RollContext,
) -> Option<WorldRollEntry> {
    let facts = RollFacts {
        roller: row.triggered_by,
        visibility: Visibility::parse(&row.visibility),
        revealed: row.revealed_at.is_some(),
    };
    let name = |id: Uuid| names.get(&id).cloned().unwrap_or_default();
    match view_of(facts, viewer) {
        RollView::Whole => {
            let roller = name(row.triggered_by);
            let revealer = row.revealed_by.map(name);
            let links = context.links(row.id);
            Some(WorldRollEntry::WorldRoll(Box::new(WorldRoll::from_row(
                row, roller, revealer, links,
            ))))
        }
        RollView::Masked => Some(WorldRollEntry::MaskedRoll(MaskedRoll::new(
            row.id,
            name(row.triggered_by),
            row.created_at,
            facts.visibility,
        ))),
        RollView::Hidden => None,
    }
}

/// Rows and the names they mention, turned into what this viewer may see.
async fn entries(
    conn: &mut sqlx::PgConnection,
    systems_dir: &str,
    world_id: Uuid,
    rows: Vec<RollRecord>,
    viewer: Viewer,
) -> Result<Vec<WorldRollEntry>, sqlx::Error> {
    let roll_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut context = RollContext::load_pg(conn, world_id, &roll_ids).await?;
    context.offer_pg(conn, systems_dir, viewer, &rows).await?;
    let ids: Vec<Uuid> = rows
        .iter()
        .flat_map(|row| std::iter::once(row.triggered_by).chain(row.revealed_by))
        .collect();
    let names = usernames_pg(conn, &ids).await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| entry_for(row, viewer, &names, &context))
        .collect())
}

/// `worldRoll`: one roll as the caller may see it. A roll hidden from the
/// caller answers exactly as one that does not exist (FR-005a).
pub async fn world_roll_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    roll_id: Uuid,
) -> GraphQLResult<Option<WorldRollEntry>> {
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let systems_dir = &state.directories.systems_dir;
    let viewer = viewer_in_world_pg(&mut conn, user_id, is_admin, world_id).await?;
    let row = sqlx::query_as!(
        RollRecord,
        r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                  result_value, created_at, outcome, visibility, label, revealed_at,
                  revealed_by, actor_id, roll_kind, check_id,
                  facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                  speaker_token_id, speaker_label
           FROM world_roll_records WHERE id = $1 AND world_id = $2 LIMIT 1"#,
        roll_id,
        world_id,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load the roll"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let cleared_at = rolls_cleared_at_pg(&mut conn, world_id)
        .await
        .map_err(|_| Error::new("Failed to load the roll"))?;
    if crate::rolls::visibility::cleared(row.created_at, cleared_at) {
        // Answered as a roll that does not exist, like a hidden one.
        return Ok(None);
    }
    Ok(entries(&mut conn, systems_dir, world_id, vec![row], viewer)
        .await
        .map_err(|_| Error::new("Failed to load the roll"))?
        .pop())
}

/// `worldRolls`: the table's rolls, newest first, before `before`. A roll
/// hidden from the caller is left out in the query, so a page is never short
/// for having held one (FR-005).
pub async fn world_rolls_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    world_id: Uuid,
    before: Option<String>,
    limit: Option<i32>,
) -> GraphQLResult<Vec<WorldRollEntry>> {
    let before = match before {
        Some(at) => Some(
            chrono::DateTime::parse_from_rfc3339(&at)
                .map_err(|_| Error::new("`before` is not a time"))?
                .with_timezone(&chrono::Utc),
        ),
        None => None,
    };
    let take = limit
        .map(i64::from)
        .unwrap_or(DEFAULT_FEED_LIMIT)
        .clamp(1, 100);
    let mut conn = crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))?;
    let systems_dir = &state.directories.systems_dir;
    let viewer = viewer_in_world_pg(&mut conn, user_id, is_admin, world_id).await?;
    let cleared_at = rolls_cleared_at_pg(&mut conn, world_id)
        .await
        .map_err(|_| Error::new("Failed to load rolls"))?;
    // The optional filters are parameters that switch themselves off when
    // null (or, for the hidden-roll filter, when the viewer runs the world),
    // so the query stays one checked statement.
    let sees_everything = viewer.is_gm || viewer.is_admin;
    let rows = sqlx::query_as!(
        RollRecord,
        r#"SELECT id, world_id, triggered_by, formula, bindings, detail, result_kind,
                  result_value, created_at, outcome, visibility, label, revealed_at,
                  revealed_by, actor_id, roll_kind, check_id,
                  facets AS "facets: Vec<Option<String>>", reroll_of, reroll_spent,
                  speaker_token_id, speaker_label
           FROM world_roll_records
           WHERE world_id = $1
             AND ($2::timestamptz IS NULL OR created_at < $2)
             AND ($3::timestamptz IS NULL OR created_at > $3)
             AND ($4 OR visibility <> $5 OR revealed_at IS NOT NULL OR triggered_by = $6)
           ORDER BY created_at DESC LIMIT $7"#,
        world_id,
        before,
        cleared_at,
        sees_everything,
        Visibility::GmOnly.as_str(),
        user_id,
        take,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|_| Error::new("Failed to load rolls"))?;
    entries(&mut conn, systems_dir, world_id, rows, viewer)
        .await
        .map_err(|_| Error::new("Failed to load rolls"))
}

/// Pure parse-only check — no evaluation, no RNG, no persistence
/// (contracts/graphql-roll.md).
pub fn validate_dice_formula_impl(formula: &str) -> bool {
    DiceFormula::parse(formula).is_ok()
}

#[derive(Default)]
pub struct RollQuery;

#[async_graphql::Object]
impl RollQuery {
    async fn world_roll_records(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        limit: Option<i32>,
    ) -> GraphQLResult<Vec<GraphQLRollRecord>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        world_roll_records_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            limit,
        )
        .await
    }

    /// Spec 081: one roll as the caller may see it; null when it does not
    /// exist or is hidden from the caller.
    async fn world_roll(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        roll_id: Uuid,
    ) -> GraphQLResult<Option<WorldRollEntry>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        world_roll_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            roll_id,
        )
        .await
    }

    /// Spec 081: the table's rolls as the caller may see them, newest first,
    /// before `before` (an RFC 3339 time, exclusive). Any member. `limit`
    /// 1–100, default 50.
    async fn world_rolls(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        before: Option<String>,
        limit: Option<i32>,
    ) -> GraphQLResult<Vec<WorldRollEntry>> {
        let state = app_state(ctx)?;
        let auth_user = authenticated_user(ctx)?;
        world_rolls_impl(
            state,
            auth_user.user_id,
            auth_user.is_admin,
            world_id,
            before,
            limit,
        )
        .await
    }

    async fn validate_dice_formula(
        &self,
        _ctx: &Context<'_>,
        formula: String,
    ) -> GraphQLResult<bool> {
        Ok(validate_dice_formula_impl(&formula))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::mutations_roll::{RollDiceInput, roll_dice_impl};
    use crate::test_support::pg::{
        insert_test_user, insert_test_world, insert_test_world_member, test_db,
    };
    use crate::test_support::test_app_state;

    struct StepRng(u64);
    impl rand::TryRng for StepRng {
        type Error = std::convert::Infallible;
        fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
            self.0 = self.0.wrapping_add(1);
            Ok(self.0 as u32)
        }
        fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
            Ok(self.try_next_u32()? as u64)
        }
        fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
            for b in dest.iter_mut() {
                *b = self.try_next_u32()? as u8;
            }
            Ok(())
        }
    }

    #[test]
    fn validate_dice_formula_accepts_well_formed_and_rejects_malformed() {
        assert!(validate_dice_formula_impl("1d20 + STAT + MODIFIERS"));
        assert!(!validate_dice_formula_impl("1d20 +"));
    }

    #[tokio::test]
    async fn non_dm_cannot_view_roll_history() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        let player_id = insert_test_user(&mut conn);
        insert_test_world_member(&mut conn, world_id, player_id, "Player");
        drop(conn);

        let result = world_roll_records_impl(&state, player_id, false, world_id, None).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn dm_sees_every_prior_roll_with_full_detail() {
        let state = test_app_state();
        let mut conn = test_db();
        let owner_id = insert_test_user(&mut conn);
        let world_id = insert_test_world(&mut conn, owner_id);
        drop(conn);

        let mut rng = StepRng(0);
        roll_dice_impl(
            &state,
            owner_id,
            RollDiceInput {
                world_id,
                formula: "1d20".to_string(),
                bindings: None,
                visibility: None,
                label: None,
                speaker_token_id: None,
            },
            &mut rng,
        )
        .await
        .unwrap();

        let history = world_roll_records_impl(&state, owner_id, false, world_id, None)
            .await
            .unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].resolution.dice.len(), 1);
    }
}
