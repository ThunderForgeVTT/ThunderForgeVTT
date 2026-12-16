//! Spec 108 US5: time and place. The world's own calendar, a date or a
//! range on an entry, and entries pinned to the world's map. A reader sees
//! dates and pins only of entries they may see.

use async_graphql::{
    Context, Error, ErrorExtensions, InputObject, Object, Result as GraphQLResult, SimpleObject,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::pool::PoolConnection;
use sqlx::{PgConnection, Postgres};
use uuid::Uuid;

use crate::auth::lore_permissions::require_lore_permission;
use crate::auth::lore_visibility::{LoreVisibility, retain_visible_pg};
use crate::auth::viewer::Viewer;
use crate::graphql::types::{ActorPermissionLevel, GraphQLLoreEntry};
use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::models::LoreEntry;
use crate::play_pause::gate::refuse_if_paused_pg;
use crate::state::AppState;

pub const MAX_MONTHS: usize = 24;
pub const MAX_DAYS: i32 = 100;
pub const MAX_ERAS: usize = 50;
const MAX_NAME_CHARS: usize = 60;
/// A world without its own calendar counts twelve numbered months of
/// thirty days (FR-030).
const PLAIN_MONTHS: i32 = 12;
const PLAIN_DAYS: i32 = 30;

/// One month of a world's year.
#[derive(SimpleObject, InputObject, Serialize, Deserialize, Debug, Clone, PartialEq)]
#[graphql(name = "CalendarMonth", input_name = "CalendarMonthInput")]
pub struct CalendarMonth {
    pub name: String,
    pub days: i32,
}

/// A named age, from its first year on.
#[derive(SimpleObject, InputObject, Serialize, Deserialize, Debug, Clone, PartialEq)]
#[graphql(name = "CalendarEra", input_name = "CalendarEraInput")]
#[serde(rename_all = "camelCase")]
pub struct CalendarEra {
    pub name: String,
    pub start_year: i32,
}

#[derive(InputObject, Debug, Clone)]
pub struct CalendarInput {
    pub months: Vec<CalendarMonth>,
    #[graphql(default)]
    pub eras: Vec<CalendarEra>,
}

/// The world's calendar, or the plain one while it has none.
#[derive(SimpleObject, Debug, Clone, PartialEq)]
pub struct WorldCalendar {
    /// The world's id: a world has one calendar.
    pub id: Uuid,
    pub months: Vec<CalendarMonth>,
    pub eras: Vec<CalendarEra>,
    pub is_default: bool,
}

impl WorldCalendar {
    fn plain(world_id: Uuid) -> Self {
        Self {
            id: world_id,
            months: (1..=PLAIN_MONTHS)
                .map(|n| CalendarMonth {
                    name: format!("Month {n}"),
                    days: PLAIN_DAYS,
                })
                .collect(),
            eras: Vec::new(),
            is_default: true,
        }
    }
}

/// A day, a month or a year on the world's calendar.
#[derive(SimpleObject, InputObject, Debug, Clone, Copy, PartialEq, Eq)]
#[graphql(input_name = "LoreDateInput")]
pub struct LoreDate {
    pub year: i32,
    pub month: Option<i32>,
    pub day: Option<i32>,
}

impl LoreDate {
    pub fn from_parts(year: Option<i32>, month: Option<i32>, day: Option<i32>) -> Option<Self> {
        year.map(|year| Self { year, month, day })
    }

    /// Orders dates: a year before any of its months, a month before any
    /// of its days.
    fn key(&self) -> (i32, i32, i32) {
        (self.year, self.month.unwrap_or(0), self.day.unwrap_or(0))
    }
}

/// Where an entry sits on the world's map, from its top left corner.
#[derive(SimpleObject, Debug, Clone, Copy, PartialEq)]
pub struct LoreMapPin {
    pub x: f64,
    pub y: f64,
}

/// One pinned entry the reader may see.
#[derive(SimpleObject, Debug, Clone, PartialEq)]
pub struct WorldLorePin {
    pub lore_entry_id: Uuid,
    pub title: String,
    pub x: f64,
    pub y: f64,
}

fn database(e: impl std::fmt::Display) -> Error {
    Error::new(format!("database error: {e}"))
}

async fn connection(state: &AppState) -> GraphQLResult<PoolConnection<Postgres>> {
    crate::db::acquire(&state.pg).await.map_err(database)
}

/// The world's calendar, or the plain one.
pub async fn calendar_of(conn: &mut PgConnection, world_id: Uuid) -> GraphQLResult<WorldCalendar> {
    let row = sqlx::query!(
        "SELECT months, eras FROM world_calendars WHERE world_id = $1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?;
    let Some(row) = row else {
        return Ok(WorldCalendar::plain(world_id));
    };
    Ok(WorldCalendar {
        id: world_id,
        months: serde_json::from_value(row.months).map_err(database)?,
        eras: serde_json::from_value(row.eras).map_err(database)?,
        is_default: false,
    })
}

fn tidy_name(name: &str, what: &str) -> GraphQLResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(Error::new(format!(
            "{what} needs a name of 1 to {MAX_NAME_CHARS} characters"
        )));
    }
    Ok(name.to_owned())
}

/// The calendar as it will be kept, or why it cannot be.
pub fn tidy_calendar(
    input: CalendarInput,
) -> GraphQLResult<(Vec<CalendarMonth>, Vec<CalendarEra>)> {
    if input.months.is_empty() || input.months.len() > MAX_MONTHS {
        return Err(Error::new(format!("A year has 1 to {MAX_MONTHS} months")));
    }
    let mut months = Vec::with_capacity(input.months.len());
    for month in input.months {
        if !(1..=MAX_DAYS).contains(&month.days) {
            return Err(Error::new(format!("A month has 1 to {MAX_DAYS} days")));
        }
        months.push(CalendarMonth {
            name: tidy_name(&month.name, "Every month")?,
            days: month.days,
        });
    }
    if input.eras.len() > MAX_ERAS {
        return Err(Error::new(format!("At most {MAX_ERAS} eras")));
    }
    let mut eras = Vec::with_capacity(input.eras.len());
    for era in input.eras {
        eras.push(CalendarEra {
            name: tidy_name(&era.name, "Every era")?,
            start_year: era.start_year,
        });
    }
    eras.sort_by_key(|e| e.start_year);
    if eras.windows(2).any(|w| w[0].start_year == w[1].start_year) {
        return Err(Error::new("Two eras cannot begin in the same year"));
    }
    Ok((months, eras))
}

/// Testable core of `setWorldCalendar`: whoever runs the world.
pub async fn set_world_calendar_pg(
    conn: &mut PgConnection,
    viewer: &Viewer,
    world_id: Uuid,
    input: CalendarInput,
) -> GraphQLResult<WorldCalendar> {
    if !viewer.runs_world_pg(conn, world_id).await {
        return Err(Error::new("Only whoever runs the world sets its calendar")
            .extend_with(|_, ext| ext.set("code", "FORBIDDEN")));
    }
    refuse_if_paused_pg(conn, world_id)
        .await
        .map_err(Error::from)?;
    let (months, eras) = tidy_calendar(input)?;
    let months = serde_json::to_value(&months).map_err(database)?;
    let eras = serde_json::to_value(&eras).map_err(database)?;
    let now = Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_calendars (world_id, months, eras, updated_by, updated_at)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (world_id) DO UPDATE
         SET months = EXCLUDED.months, eras = EXCLUDED.eras,
             updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at",
        world_id,
        months,
        eras,
        viewer.user_id,
        now,
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    calendar_of(conn, world_id).await
}

/// Why `date` is not a day of `calendar`, if it is not.
pub fn check_date(calendar: &WorldCalendar, date: &LoreDate) -> GraphQLResult<()> {
    match (date.month, date.day) {
        (None, Some(_)) => Err(Error::new("A day needs its month")),
        (None, None) => Ok(()),
        (Some(month), day) => {
            let Some(m) = usize::try_from(month)
                .ok()
                .and_then(|m| m.checked_sub(1))
                .and_then(|m| calendar.months.get(m))
            else {
                return Err(Error::new(format!(
                    "The year has {} months",
                    calendar.months.len()
                )));
            };
            match day {
                Some(day) if !(1..=m.days).contains(&day) => {
                    Err(Error::new(format!("{} has {} days", m.name, m.days)))
                }
                _ => Ok(()),
            }
        }
    }
}

async fn load_entry(conn: &mut PgConnection, id: Uuid) -> GraphQLResult<LoreEntry> {
    sqlx::query_as!(
        LoreEntry,
        "SELECT id, world_id, title, slug, content, current_revision_id, created_by,
                created_at, updated_at, parent_id, hidden, cover_asset_id, cover_focal_x,
                cover_focal_y, lead_asset_id, lead_caption, drop_cap, kind, field_values,
                date_start_year, date_start_month, date_start_day, date_end_year,
                date_end_month, date_end_day
         FROM world_lore_entries WHERE id = $1",
        id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)?
    .ok_or_else(|| Error::new("lore entry not found"))
}

/// Testable core of `setLoreEntryDate`. No start clears the date; an end
/// needs a start and comes no earlier.
pub async fn set_lore_entry_date_pg(
    conn: &mut PgConnection,
    lore_entry_id: Uuid,
    start: Option<LoreDate>,
    end: Option<LoreDate>,
) -> GraphQLResult<LoreEntry> {
    let entry = load_entry(conn, lore_entry_id).await?;
    refuse_if_paused_pg(conn, entry.world_id)
        .await
        .map_err(Error::from)?;
    let calendar = calendar_of(conn, entry.world_id).await?;
    match (&start, &end) {
        (None, Some(_)) => return Err(Error::new("An end needs a start")),
        (Some(s), Some(e)) if e.key() < s.key() => {
            return Err(Error::new("The end comes before the start"));
        }
        _ => {}
    }
    for date in start.iter().chain(end.iter()) {
        check_date(&calendar, date)?;
    }
    let part = |d: &Option<LoreDate>| {
        (
            d.map(|d| d.year),
            d.and_then(|d| d.month),
            d.and_then(|d| d.day),
        )
    };
    let (sy, sm, sd) = part(&start);
    let (ey, em, ed) = part(&end);
    sqlx::query!(
        "UPDATE world_lore_entries
         SET date_start_year = $2, date_start_month = $3, date_start_day = $4,
             date_end_year = $5, date_end_month = $6, date_end_day = $7, updated_at = $8
         WHERE id = $1",
        entry.id,
        sy,
        sm,
        sd,
        ey,
        em,
        ed,
        Utc::now().naive_utc(),
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    load_entry(conn, entry.id).await
}

fn place(x: f64, y: f64) -> GraphQLResult<(f32, f32)> {
    let inside = |v: f64| v.is_finite() && (0.0..=1.0).contains(&v);
    if !inside(x) || !inside(y) {
        return Err(Error::new("A pin sits on the map: x and y run from 0 to 1"));
    }
    Ok((x as f32, y as f32))
}

/// Testable core of `setLoreMapPin`.
pub async fn set_lore_map_pin_pg(
    conn: &mut PgConnection,
    by: Uuid,
    lore_entry_id: Uuid,
    x: f64,
    y: f64,
) -> GraphQLResult<LoreEntry> {
    let (x, y) = place(x, y)?;
    let entry = load_entry(conn, lore_entry_id).await?;
    refuse_if_paused_pg(conn, entry.world_id)
        .await
        .map_err(Error::from)?;
    let now = Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_lore_map_pins (lore_entry_id, world_id, x, y, updated_by, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (lore_entry_id) DO UPDATE
         SET x = EXCLUDED.x, y = EXCLUDED.y, updated_by = EXCLUDED.updated_by,
             updated_at = EXCLUDED.updated_at",
        entry.id,
        entry.world_id,
        x,
        y,
        by,
        now,
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    Ok(entry)
}

/// Testable core of `removeLoreMapPin`.
pub async fn remove_lore_map_pin_pg(
    conn: &mut PgConnection,
    lore_entry_id: Uuid,
) -> GraphQLResult<bool> {
    let entry = load_entry(conn, lore_entry_id).await?;
    refuse_if_paused_pg(conn, entry.world_id)
        .await
        .map_err(Error::from)?;
    let removed = sqlx::query!(
        "DELETE FROM world_lore_map_pins WHERE lore_entry_id = $1",
        lore_entry_id
    )
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    Ok(removed.rows_affected() > 0)
}

/// A pinned entry, with what the visibility rule needs.
struct PinRow {
    id: Uuid,
    title: String,
    hidden: bool,
    x: f32,
    y: f32,
}

/// Testable core of `worldLorePins`: pins of entries `viewer` may see.
pub async fn world_lore_pins_pg(
    conn: &mut PgConnection,
    viewer: Viewer,
    world_id: Uuid,
) -> GraphQLResult<Vec<WorldLorePin>> {
    let rows = sqlx::query_as!(
        PinRow,
        "SELECT e.id, e.title, e.hidden, p.x, p.y
         FROM world_lore_map_pins p
         INNER JOIN world_lore_entries e ON e.id = p.lore_entry_id
         WHERE p.world_id = $1",
        world_id
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(database)?;
    let mut seen = retain_visible_pg(conn, viewer, world_id, rows, |row| LoreVisibility {
        id: row.id,
        hidden: row.hidden,
    })
    .await
    .map_err(database)?
    .into_iter()
    .filter(|row| !row.title.is_empty())
    .map(|row| WorldLorePin {
        lore_entry_id: row.id,
        title: row.title,
        x: f64::from(row.x),
        y: f64::from(row.y),
    })
    .collect::<Vec<_>>();
    seen.sort_by_key(|p| p.title.to_lowercase());
    Ok(seen)
}

/// The pin of an entry the caller already may see.
pub async fn pin_of(ctx: &Context<'_>, lore_entry_id: Uuid) -> GraphQLResult<Option<LoreMapPin>> {
    let mut conn = connection(app_state(ctx)?).await?;
    sqlx::query!(
        "SELECT x, y FROM world_lore_map_pins WHERE lore_entry_id = $1",
        lore_entry_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(database)
    .map(|p| {
        p.map(|row| LoreMapPin {
            x: f64::from(row.x),
            y: f64::from(row.y),
        })
    })
}

async fn editor_of(ctx: &Context<'_>, lore_entry_id: Uuid) -> GraphQLResult<Uuid> {
    let user = authenticated_user(ctx)?;
    require_lore_permission(
        app_state(ctx)?,
        user.user_id,
        user.is_admin,
        lore_entry_id,
        ActorPermissionLevel::Editor,
    )
    .await?;
    Ok(user.user_id)
}

async fn visible_world(ctx: &Context<'_>, world_id: Uuid) -> GraphQLResult<Viewer> {
    let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
    crate::graphql::require_visible_world(
        app_state(ctx)?,
        viewer.user_id,
        viewer.is_admin,
        world_id,
    )
    .await?;
    Ok(viewer)
}

#[derive(Default)]
pub struct LoreTimePlaceQuery;

#[Object]
impl LoreTimePlaceQuery {
    /// The world's calendar: its months, their lengths and its eras; a
    /// plain twelve-month year while the Game Master has set none.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_calendar(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<WorldCalendar> {
        visible_world(ctx, world_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        calendar_of(&mut conn, world_id).await
    }

    /// Entries pinned to the world's map, as the reader may see them.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_lore_pins(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<Vec<WorldLorePin>> {
        let viewer = visible_world(ctx, world_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        world_lore_pins_pg(&mut conn, viewer, world_id).await
    }
}

#[derive(Default)]
pub struct LoreTimePlaceMutation;

#[Object]
impl LoreTimePlaceMutation {
    /// Set the world's calendar: month names and lengths, and named eras.
    /// Dates already given keep their numbers.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), None))]
    async fn set_world_calendar(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        input: CalendarInput,
    ) -> GraphQLResult<WorldCalendar> {
        authenticated_user(ctx)?;
        let viewer = crate::auth::viewer::viewer_for(ctx, world_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        set_world_calendar_pg(&mut conn, &viewer, world_id, input).await
    }

    /// Date an entry on the world's calendar: a year, a month or a day,
    /// and optionally an end. No start clears the date.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn set_lore_entry_date(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        start: Option<LoreDate>,
        end: Option<LoreDate>,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        editor_of(ctx, lore_entry_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        set_lore_entry_date_pg(&mut conn, lore_entry_id, start, end)
            .await
            .map(GraphQLLoreEntry::from)
    }

    /// Pin an entry to a spot on the world's map, x and y from 0 to 1
    /// across and down. An entry has one pin; pinning again moves it.
    #[graphql(directive = mcp::apply("lore:write".to_owned(), Some("lore_entry".to_owned())))]
    async fn set_lore_map_pin(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
        x: f64,
        y: f64,
    ) -> GraphQLResult<GraphQLLoreEntry> {
        let by = editor_of(ctx, lore_entry_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        set_lore_map_pin_pg(&mut conn, by, lore_entry_id, x, y)
            .await
            .map(GraphQLLoreEntry::from)
    }

    /// Take an entry's pin off the map.
    #[graphql(directive = crate::mcp::directive::mcp::apply(crate::mcp::scopes::CONTENT_DELETE.to_owned(), None))]
    async fn remove_lore_map_pin(
        &self,
        ctx: &Context<'_>,
        lore_entry_id: Uuid,
    ) -> GraphQLResult<bool> {
        editor_of(ctx, lore_entry_id).await?;
        let mut conn = connection(app_state(ctx)?).await?;
        remove_lore_map_pin_pg(&mut conn, lore_entry_id).await
    }
}

#[cfg(test)]
#[path = "lore_time_place_tests.rs"]
mod tests;
