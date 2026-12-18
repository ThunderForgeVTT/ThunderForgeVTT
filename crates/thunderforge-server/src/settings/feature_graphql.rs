//! `adminFeatures` and `applyInstanceSettings` (spec 115, contracts/graphql.md).
//!
//! Beside `graphql.rs` rather than in it, so the cards and the bulk write read
//! together. Administrators only, like every settings surface: hiding a
//! section in the web is a courtesy, and these refuse anyone else.

use async_graphql::{Context, InputObject, Object, Result as GraphQLResult, SimpleObject};

use super::apply::{Change, apply_settings};
use super::feature_cards::{FEATURE_CARDS, FeatureCard, is_on, locked_off_by, switch_source};
use super::graphql::{GraphQLResolvedSetting, GraphQLSettingSource};
use super::registry::Kind;
use super::resolver::{Settings, Source, resolve_all};
use super::sections::section_for_group;
use crate::graphql::{admin_user, app_state};
use crate::readiness::ReadinessReport;

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "FeatureNeed")]
pub struct GraphQLFeatureNeed {
    pub capability: String,
    pub sentence: String,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "AdminFeature")]
pub struct GraphQLAdminFeature {
    pub id: String,
    pub switch_key: String,
    pub name: String,
    pub description: String,
    pub on: bool,
    pub source: GraphQLSettingSource,
    /// The variable that fixed the switch, when the environment did.
    pub fixed_by: Option<String>,
    /// What locks the card off, e.g. `TELEMETRY=false`.
    pub locked_off_by: Option<String>,
    pub needs: Vec<String>,
    pub needs_unmet: Vec<GraphQLFeatureNeed>,
    pub when_on: String,
    pub when_off: String,
    pub sections: Vec<String>,
    pub guided_setup: Option<String>,
    /// Whether any of its sections' settings has been given a value.
    pub setup_completed: bool,
}

#[derive(InputObject, Debug, Clone)]
#[graphql(name = "SettingValueInput")]
pub struct GraphQLSettingValueInput {
    pub key: String,
    /// Null clears the stored value.
    pub value: Option<String>,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "ApplyRefusal")]
pub struct GraphQLApplyRefusal {
    pub key: String,
    pub reason: String,
}

#[derive(SimpleObject, Debug, Clone)]
#[graphql(name = "ApplyResult")]
pub struct GraphQLApplyResult {
    pub applied: bool,
    pub change_set_id: Option<String>,
    pub settings: Vec<GraphQLResolvedSetting>,
    /// Cards switched on because the one asked for needs them.
    pub also_turned_on: Vec<String>,
    /// Non-empty means nothing was written.
    pub refusals: Vec<GraphQLApplyRefusal>,
}

fn unmet(card: &FeatureCard, readiness: &ReadinessReport) -> Vec<GraphQLFeatureNeed> {
    card.needs_capabilities
        .iter()
        .filter_map(|c| {
            let report = readiness.capabilities.iter().find(|r| r.key == c.key())?;
            if report.available || !report.applicable {
                return None;
            }
            Some(GraphQLFeatureNeed {
                capability: report.label.to_string(),
                sentence: report
                    .gaps
                    .first()
                    .map_or_else(|| report.label.to_string(), |g| g.what_to_set.clone()),
            })
        })
        .collect()
}

fn setup_completed(card: &FeatureCard, settings: &Settings) -> bool {
    settings.all().any(|r| {
        let d = r.declaration();
        d.key != card.switch_key
            && d.kind != Kind::Bool
            && card.sections.contains(&section_for_group(d.group))
            && r.source != Source::Default
    })
}

pub fn feature_state(
    card: &FeatureCard,
    settings: &Settings,
    readiness: &ReadinessReport,
) -> GraphQLAdminFeature {
    let locked = locked_off_by(card);
    let (source, fixed_by) = switch_source(settings, card);
    GraphQLAdminFeature {
        id: card.id.to_string(),
        switch_key: card.switch_key.to_string(),
        name: card.name.to_string(),
        description: card.description.to_string(),
        on: locked.is_none() && is_on(settings, card),
        source: source.into(),
        fixed_by: fixed_by.map(str::to_string),
        locked_off_by: locked,
        needs: card.needs.iter().map(|n| (*n).to_string()).collect(),
        needs_unmet: unmet(card, readiness),
        when_on: card.when_on.to_string(),
        when_off: card.when_off.to_string(),
        sections: card.sections.iter().map(|s| (*s).to_string()).collect(),
        guided_setup: card.guided_setup.map(str::to_string),
        setup_completed: setup_completed(card, settings),
    }
}

#[derive(Default)]
pub struct AdminFeaturesQuery;

#[Object]
impl AdminFeaturesQuery {
    /// One card per feature, with its state. Administrators only.
    async fn admin_features(&self, ctx: &Context<'_>) -> GraphQLResult<Vec<GraphQLAdminFeature>> {
        let state = app_state(ctx)?;
        let _ = admin_user(ctx)?;
        let settings = resolve_all(state).await?;
        let readiness = crate::readiness::report(state).await?;
        Ok(FEATURE_CARDS
            .iter()
            .map(|card| feature_state(card, &settings, &readiness))
            .collect())
    }
}

#[derive(Default)]
pub struct ApplySettingsMutation;

#[Object]
impl ApplySettingsMutation {
    /// Validate every change, then write them all as one change set, or none.
    /// Switching a feature on also switches on the features it needs.
    /// Administrators only.
    async fn apply_instance_settings(
        &self,
        ctx: &Context<'_>,
        changes: Vec<GraphQLSettingValueInput>,
    ) -> GraphQLResult<GraphQLApplyResult> {
        let state = app_state(ctx)?;
        let admin = admin_user(ctx)?;
        let changes: Vec<Change> = changes
            .into_iter()
            .map(|c| Change {
                key: c.key,
                value: c.value,
            })
            .collect();
        Ok(
            match apply_settings(state, &changes, Some(admin.user_id)).await? {
                Ok(applied) => GraphQLApplyResult {
                    applied: true,
                    change_set_id: Some(applied.change_set_id.to_string()),
                    settings: applied
                        .settings
                        .iter()
                        .map(GraphQLResolvedSetting::from)
                        .collect(),
                    also_turned_on: applied
                        .also_turned_on
                        .iter()
                        .map(|s| (*s).to_string())
                        .collect(),
                    refusals: Vec::new(),
                },
                Err(refusals) => GraphQLApplyResult {
                    applied: false,
                    change_set_id: None,
                    settings: Vec::new(),
                    also_turned_on: Vec::new(),
                    refusals: refusals
                        .into_iter()
                        .map(|r| GraphQLApplyRefusal {
                            key: r.key,
                            reason: r.reason,
                        })
                        .collect(),
                },
            },
        )
    }
}
