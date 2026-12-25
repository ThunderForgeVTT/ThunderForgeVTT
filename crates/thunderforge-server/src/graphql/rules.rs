//! Spec 126 US4 (R12-R14): rules statuses, a world's coverage, and Game
//! Master marks, over GraphQL.

use async_graphql::{
    Context, Enum, Error, ErrorExtensions, Object, Result as GraphQLResult, SimpleObject,
};
use thunderforge_rules::status::{Coverage, RulesStatus, StatusKind};
use uuid::Uuid;

use crate::graphql::{app_state, authenticated_user};
use crate::mcp::directive::mcp;
use crate::rules::coverage::{CoverageRefusal, NOT_GM, world_coverage_pg};
use crate::rules::marks::{MarkRefusal, clear_mark_pg, set_mark_pg};

#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
#[graphql(name = "RulesStatusKind")]
pub enum GraphQLStatusKind {
    Runs,
    Partly,
    Ruling,
}

impl From<StatusKind> for GraphQLStatusKind {
    fn from(kind: StatusKind) -> Self {
        match kind {
            StatusKind::Runs => Self::Runs,
            StatusKind::Partly => Self::Partly,
            StatusKind::Ruling => Self::Ruling,
        }
    }
}

/// A part of an entry's rule the engine does not run.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "RulesUnexpressed")]
pub struct GraphQLUnexpressed {
    pub text: String,
    /// `save_with_condition`, `area`, `difficult_terrain`, `forced_movement`,
    /// `summon`, `healing_rider`, `sight_rule` or `other`; null when the
    /// part is a Game Master's note.
    pub missing_kind: Option<String>,
}

/// How much of an entry the engine runs (R12), derived each time.
#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "RulesStatus")]
pub struct GraphQLRulesStatus {
    pub status: GraphQLStatusKind,
    pub unexpressed: Vec<GraphQLUnexpressed>,
    /// A Game Master marked it "needs a ruling" (FR-032).
    pub marked_by_gm: bool,
    /// The book page the entry came from, when it came from one.
    pub source_page: Option<i32>,
}

fn missing_kind_word(kind: thunderforge_rules::block::MissingKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "other".to_string())
}

impl GraphQLRulesStatus {
    pub fn of(status: RulesStatus, source_page: Option<i32>) -> Self {
        Self {
            status: status.status.into(),
            unexpressed: status
                .unexpressed
                .into_iter()
                .map(|u| GraphQLUnexpressed {
                    text: u.text,
                    missing_kind: u.missing_kind.map(missing_kind_word),
                })
                .collect(),
            marked_by_gm: status.marked_by_gm,
            source_page,
        }
    }
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "RulesCoverageKind")]
pub struct GraphQLCoverageKind {
    pub kind: String,
    pub runs: i32,
    pub partly: i32,
    pub ruling: i32,
    pub marked_by_gm: i32,
    pub total: i32,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "RulesCoverageMissing")]
pub struct GraphQLCoverageMissing {
    pub missing_kind: String,
    pub entries: i32,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "RulesCoverage")]
pub struct GraphQLCoverage {
    pub kinds: Vec<GraphQLCoverageKind>,
    pub missing: Vec<GraphQLCoverageMissing>,
}

fn int(n: u32) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

impl From<Coverage> for GraphQLCoverage {
    fn from(c: Coverage) -> Self {
        Self {
            kinds: c
                .kinds
                .into_iter()
                .map(|k| GraphQLCoverageKind {
                    kind: k.kind,
                    runs: int(k.runs),
                    partly: int(k.partly),
                    ruling: int(k.ruling),
                    marked_by_gm: int(k.marked_by_gm),
                    total: int(k.total),
                })
                .collect(),
            missing: c
                .missing
                .into_iter()
                .map(|m| GraphQLCoverageMissing {
                    missing_kind: missing_kind_word(m.missing_kind),
                    entries: int(m.entries),
                })
                .collect(),
        }
    }
}

async fn conn_of(ctx: &Context<'_>) -> GraphQLResult<sqlx::pool::PoolConnection<sqlx::Postgres>> {
    let state = app_state(ctx)?;
    crate::db::acquire(&state.pg)
        .await
        .map_err(|_| Error::new("Failed to get DB connection"))
}

fn mark_error(refusal: MarkRefusal) -> Error {
    let code = match refusal {
        MarkRefusal::NotGm => "NOT_GM",
        MarkRefusal::UnknownKind => "UNKNOWN_ENTRY_KIND",
        MarkRefusal::NoteTooLong => "NOTE_TOO_LONG",
        MarkRefusal::Failed(_) => "FAILED",
    };
    Error::new(refusal.message()).extend_with(|_, e| e.set("code", code))
}

#[derive(Default)]
pub struct RulesQuery;

#[Object]
impl RulesQuery {
    /// R14: how much of this world's rules content the engine runs, per
    /// kind, and the missing pieces that would move the most entries.
    /// Game Masters only.
    #[graphql(directive = mcp::apply("world:read".to_owned(), None))]
    async fn world_rules_coverage(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
    ) -> GraphQLResult<GraphQLCoverage> {
        let user = authenticated_user(ctx)?;
        let state = app_state(ctx)?;
        let mut conn = conn_of(ctx).await?;
        match world_coverage_pg(
            &mut conn,
            &state.directories.systems_dir,
            world_id,
            user.user_id,
            user.is_admin,
        )
        .await
        {
            Ok(c) => Ok(c.into()),
            Err(CoverageRefusal::NotGm) => {
                Err(Error::new(NOT_GM).extend_with(|_, e| e.set("code", "NOT_GM")))
            }
            Err(CoverageRefusal::NotFound) => Err(Error::new("World not found")),
            Err(CoverageRefusal::Failed(_)) => Err(Error::new("Failed to read the coverage")),
        }
    }
}

#[derive(Default)]
pub struct RulesMutation;

#[Object]
impl RulesMutation {
    /// R13: mark an entry "needs a ruling" (an `ability`, `item`,
    /// `compendium_entry` or `condition`), with an optional note. Game
    /// Masters only; a mark never raises a status (FR-032).
    #[graphql(directive = mcp::apply("items:write".to_owned(), None))]
    async fn set_rules_mark(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        entry_kind: String,
        entry_id: String,
        note: Option<String>,
    ) -> GraphQLResult<bool> {
        let user = authenticated_user(ctx)?;
        let mut conn = conn_of(ctx).await?;
        crate::play_pause::gate::refuse_if_paused_pg(&mut conn, world_id).await?;
        set_mark_pg(
            &mut conn,
            world_id,
            &entry_kind,
            &entry_id,
            note.as_deref(),
            user.user_id,
            user.is_admin,
        )
        .await
        .map_err(mark_error)?;
        Ok(true)
    }

    /// R13: take an entry's "needs a ruling" mark away. An edit of the mark,
    /// not a removal of content, so it shares `items:write` with
    /// `setRulesMark` (owner, 2026-12-24; contracts/graphql.md).
    #[graphql(directive = mcp::apply("items:write".to_owned(), None))]
    async fn clear_rules_mark(
        &self,
        ctx: &Context<'_>,
        world_id: Uuid,
        entry_kind: String,
        entry_id: String,
    ) -> GraphQLResult<bool> {
        let user = authenticated_user(ctx)?;
        let mut conn = conn_of(ctx).await?;
        crate::play_pause::gate::refuse_if_paused_pg(&mut conn, world_id).await?;
        clear_mark_pg(
            &mut conn,
            world_id,
            &entry_kind,
            &entry_id,
            user.user_id,
            user.is_admin,
        )
        .await
        .map_err(mark_error)?;
        Ok(true)
    }
}
