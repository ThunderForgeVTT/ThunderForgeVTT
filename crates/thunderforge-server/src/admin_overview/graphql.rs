//! `adminAttention` and `adminHealth` (spec 115, contracts/graphql.md).
//! Administrators only. Timestamps are RFC 3339 strings, as the settings
//! surface's are.

use async_graphql::{Context, Enum, Object, Result as GraphQLResult, SimpleObject};

use super::health::{HealthPart, Part, State, health};
use super::{AttentionItem, AttentionKind, attention};
use crate::graphql::{admin_user, app_state};

#[derive(Enum, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(name = "AttentionKind")]
pub enum GraphQLAttentionKind {
    CapabilityGap,
    ModerationDeadline,
    LegalEnquiry,
    FeedbackUnsent,
    MailUndelivered,
}

impl From<AttentionKind> for GraphQLAttentionKind {
    fn from(k: AttentionKind) -> Self {
        match k {
            AttentionKind::CapabilityGap => Self::CapabilityGap,
            AttentionKind::ModerationDeadline => Self::ModerationDeadline,
            AttentionKind::LegalEnquiry => Self::LegalEnquiry,
            AttentionKind::FeedbackUnsent => Self::FeedbackUnsent,
            AttentionKind::MailUndelivered => Self::MailUndelivered,
        }
    }
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "AttentionItem")]
pub struct GraphQLAttentionItem {
    pub kind: GraphQLAttentionKind,
    pub count: i64,
    pub earliest_deadline: Option<String>,
    pub sentence: String,
    /// The admin section that resolves it.
    pub section: String,
    pub anchor: Option<String>,
}

impl From<AttentionItem> for GraphQLAttentionItem {
    fn from(i: AttentionItem) -> Self {
        Self {
            kind: i.kind.into(),
            count: i.count,
            earliest_deadline: i.earliest_deadline.map(|d| d.to_rfc3339()),
            sentence: i.sentence,
            section: i.section.to_string(),
            anchor: i.anchor,
        }
    }
}

#[derive(Enum, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(name = "HealthPartKind")]
pub enum GraphQLHealthPartKind {
    Database,
    Storage,
    Mail,
    Telemetry,
}

#[derive(Enum, Copy, Clone, Eq, PartialEq, Debug)]
#[graphql(name = "HealthState")]
pub enum GraphQLHealthState {
    Ok,
    Failing,
    Off,
    TimedOut,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "HealthPart")]
pub struct GraphQLHealthPart {
    pub part: GraphQLHealthPartKind,
    pub state: GraphQLHealthState,
    pub checked_at: String,
    pub sentence: String,
}

impl From<HealthPart> for GraphQLHealthPart {
    fn from(h: HealthPart) -> Self {
        Self {
            part: match h.part {
                Part::Database => GraphQLHealthPartKind::Database,
                Part::Storage => GraphQLHealthPartKind::Storage,
                Part::Mail => GraphQLHealthPartKind::Mail,
                Part::Telemetry => GraphQLHealthPartKind::Telemetry,
            },
            state: match h.state {
                State::Ok => GraphQLHealthState::Ok,
                State::Failing => GraphQLHealthState::Failing,
                State::Off => GraphQLHealthState::Off,
                State::TimedOut => GraphQLHealthState::TimedOut,
            },
            checked_at: h.checked_at.to_rfc3339(),
            sentence: h.sentence,
        }
    }
}

#[derive(Default)]
pub struct AdminOverviewQuery;

#[Object]
impl AdminOverviewQuery {
    /// What is waiting on an administrator, deadline first. Administrators
    /// only.
    async fn admin_attention(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<GraphQLAttentionItem>> {
        let state = app_state(ctx)?;
        let _ = admin_user(ctx)?;
        Ok(attention(state)
            .await?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Database, file storage, mail and telemetry, each given three seconds.
    /// Administrators only.
    async fn admin_health(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<GraphQLHealthPart>> {
        let state = app_state(ctx)?;
        let _ = admin_user(ctx)?;
        Ok(health(state).await.into_iter().map(Into::into).collect())
    }
}
