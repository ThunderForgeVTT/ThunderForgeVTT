//! Runs a tool call as the person who connected (spec 107, research R4).
//!
//! In order: the switch and the account's standing, the rate limit, the
//! tool's scope, the reach of its arguments, then the schema itself, in
//! process, exactly as the person's own browser would call it, except that
//! `is_admin` is false: a site administrator's assistant is a member's
//! assistant (FR-013). Every call is audited, whatever its outcome.

use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use rmcp::RoleServer;
use rmcp::service::RequestContext;
use serde_json::Value;
use thunderforge_mcp::server::{ToolCall, ToolError, ToolExecutor};
use thunderforge_mcp::surface::OperationKind;
use thunderforge_mcp::{GraphQlRequest, ToolDescriptor};
use uuid::Uuid;

use super::access::may_connect_given;
use super::audit::{CallRecord, Outcome, record_call};
use super::grant::{McpCall, McpGrant, world_capabilities_pg};
use super::provenance::{AssistantWrite, Kind, content_ids, record_assistant_write_pg};
use super::rate::ToolLimits;
use super::reach::{self, Reached, Refused};
use crate::admin::user_role;
use crate::auth::viewer::ViewAsRequest;
use crate::auth::world_membership::actor_in_world_pg;
use crate::auth_middleware::AuthenticatedUser;
use crate::state::AppState;

/// One tool call, everything the executor needs, with no transport in it.
pub struct Call<'a> {
    pub grant: &'a McpGrant,
    pub tool: &'a ToolDescriptor,
    /// The arguments as sent, for the reach check and the byte count.
    pub arguments: &'a serde_json::Map<String, Value>,
    pub request: GraphQlRequest,
}

/// Runs calls against any async-graphql schema: the merged `AppSchema` in
/// the app, a smaller one in tests.
pub struct ThunderForgeExecutor<E> {
    state: AppState,
    schema: E,
    rate: Arc<ToolLimits>,
    /// `Some` only in tests: the switch's value, instead of reading it.
    switch: Option<bool>,
    /// The instance's public origin, for links a tool hands out.
    origin: Option<String>,
}

impl<E: async_graphql::Executor> ThunderForgeExecutor<E> {
    pub fn new(state: AppState, schema: E) -> Self {
        Self {
            state,
            schema,
            rate: Arc::new(ToolLimits::default()),
            switch: None,
            origin: None,
        }
    }

    /// The instance's public origin, put on every call for the links a tool
    /// hands out (`assistantImportLink`).
    pub fn with_origin(mut self, origin: &str) -> Self {
        self.origin = Some(origin.to_owned());
        self
    }

    /// Tests only: the switch is instance-wide, so a test that turned it on
    /// would race every other test reading it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_switch(mut self, on: bool) -> Self {
        self.switch = Some(on);
        self
    }

    #[cfg(test)]
    pub(crate) fn with_rate(mut self, limits: ToolLimits) -> Self {
        self.rate = Arc::new(limits);
        self
    }

    pub async fn run(&self, call: Call<'_>) -> Result<Value, ToolError> {
        // Spec 107 (R13): one span per call, naming the tool (a schema
        // field's name) and the outcome, and nothing about who or what.
        let span = tracing::info_span!(
            target: crate::telemetry::SPAN_TARGET,
            "mcp.tool_call",
            tool = %call.tool.name,
            outcome = tracing::field::Empty,
        );
        let started = Instant::now();
        let bytes_in = serde_json::to_vec(call.arguments).map_or(0, |b| b.len());
        let result = tracing::Instrument::instrument(self.run_unaudited(&call), span.clone()).await;
        let (outcome, bytes_out) = match &result {
            Ok(value) => (
                Outcome::Ok,
                serde_json::to_vec(value).map_or(0, |b| b.len()),
            ),
            Err(Stopped::RateLimited(_)) => (Outcome::RateLimited, 0),
            Err(Stopped::Refused(_)) => (Outcome::Refused, 0),
            Err(Stopped::Failed(_)) => (Outcome::Error, 0),
        };
        span.record("outcome", outcome.as_str());
        if let Some(r) = crate::telemetry::instruments::recorders() {
            let outcome = opentelemetry::KeyValue::new("outcome", outcome.as_str());
            r.mcp_calls.add(1, std::slice::from_ref(&outcome));
            if matches!(result, Err(Stopped::RateLimited(_))) {
                r.mcp_rate_limited.add(1, &[]);
            }
        }
        self.audit(CallRecord {
            connection_id: call.grant.connection_id,
            tool: &call.tool.name,
            outcome,
            duration_ms: started.elapsed().as_millis(),
            bytes_in,
            bytes_out,
        })
        .await;
        result.map_err(Stopped::into_tool_error)
    }

    async fn run_unaudited(&self, call: &Call<'_>) -> Result<Value, Stopped> {
        let grant = call.grant;
        match may_connect_given(&self.state, grant.user_id, self.switch).await {
            Ok(Ok(())) => {}
            Ok(Err(refusal)) => return Err(Stopped::Refused(refusal.message().to_owned())),
            Err(e) => return Err(Stopped::Failed(vec![e])),
        }
        if let Err(wait) = self.rate.check(grant.connection_id, &call.tool.name) {
            return Err(Stopped::RateLimited(format!(
                "refused: too many calls; try again in {} seconds",
                wait.as_secs().max(1)
            )));
        }
        if !grant.scopes.contains(&call.tool.scope) {
            return Err(Stopped::Refused(format!(
                "refused: this connection was not granted `{}`",
                call.tool.scope
            )));
        }
        let since = chrono::Utc::now().naive_utc();
        let (worlds, gm_character) = self.check_reach(call).await?;
        let as_gm_character = gm_character.is_some();
        // A Game Master's character reads as a player; its writes run as the
        // Game Master, narrowed by the reach check (research R6).
        let read_as = gm_character.filter(|_| call.tool.operation != OperationKind::Mutation);
        let mut data = self.execute(call, read_as).await?;
        if let Some(written) = self.record_provenance(call, &data, &worlds, since).await {
            self.refresh_tag(call, &mut data, written).await;
        }
        if as_gm_character && call.tool.operation == OperationKind::Mutation {
            return Ok(written_only(call, &data));
        }
        Ok(data)
    }

    /// After a write that says what it writes: the tag, the write and event
    /// 45 (US2). The content already exists, so a failure here is logged,
    /// not returned.
    async fn record_provenance(
        &self,
        call: &Call<'_>,
        data: &Value,
        worlds: &[Uuid],
        since: chrono::NaiveDateTime,
    ) -> Option<(Kind, Uuid)> {
        if call.tool.operation != OperationKind::Mutation
            || !super::scopes::is_write(&call.tool.scope)
        {
            return None;
        }
        let kind = call.tool.writes.as_deref().and_then(Kind::parse)?;
        let written = content_ids(kind, &call.tool.name, data, call.arguments);
        let Some(first) = written.first().copied() else {
            tracing::warn!(tool = %call.tool.name, "assistant write not tagged: no content id");
            return None;
        };
        let world_id = match kind {
            Kind::CollectionEntry => None,
            _ => worlds.first().copied(),
        };
        let Ok(mut conn) = crate::db::acquire(&self.state.pg).await else {
            tracing::warn!("assistant write not tagged: no DB connection");
            return None;
        };
        let grant = call.grant;
        let bytes = serde_json::to_vec(call.arguments).map_or(0, |b| b.len());
        for content_id in written {
            let recorded = record_assistant_write_pg(
                &mut conn,
                &AssistantWrite {
                    kind,
                    content_id,
                    world_id,
                    connection_id: Some(grant.connection_id),
                    user_id: grant.user_id,
                    client_name: &grant.client_name,
                    tool: &call.tool.name,
                    bytes,
                    since,
                },
            )
            .await;
            if recorded.is_err() {
                tracing::warn!(tool = %call.tool.name, "assistant write not tagged");
                return None;
            }
        }
        Some((kind, first))
    }

    /// The write's own answer was built before its tag was recorded, so it
    /// would say `aiAssisted: null`. Fill it in from the tag just written,
    /// when the answer is the content that was tagged.
    async fn refresh_tag(&self, call: &Call<'_>, data: &mut Value, (kind, id): (Kind, Uuid)) {
        let Some(result) = data.get_mut(&call.tool.name).and_then(Value::as_object_mut) else {
            return;
        };
        let answers_for = result
            .get("id")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok());
        if !result.contains_key("aiAssisted") || answers_for != Some(id) {
            return;
        }
        let Ok(mut conn) = crate::db::acquire(&self.state.pg).await else {
            return;
        };
        let tag = super::ai_tag::tags(&mut conn, &[(kind, id)])
            .await
            .map(|mut t| t.remove(&(kind, id)));
        if let Ok(Some(tag)) = tag {
            result.insert(
                "aiAssisted".to_owned(),
                serde_json::json!({
                    "client": tag.client,
                    "lastClient": tag.last_client,
                    "firstAt": tag.first_at.to_rfc3339(),
                }),
            );
        }
    }

    /// The worlds the call reaches, once it may, and whether it reaches one
    /// as a Game Master's character (research R6).
    /// The worlds a call reaches, and the character when it runs under a Game
    /// Master's character connection.
    async fn check_reach(&self, call: &Call<'_>) -> Result<(Vec<Uuid>, Option<Uuid>), Stopped> {
        let ids = reach::collect_tool_ids(&call.tool.name, &Value::Object(call.arguments.clone()));
        let grant = call.grant.clone();
        // A write scope's tool, with the kind it writes ("" when it writes
        // no content, as a source link does).
        let writes: Option<String> = super::scopes::is_write(&call.tool.scope).then(|| {
            if call.tool.scope == super::scopes::IMAGES_GENERATE {
                reach::PICTURE_WRITES.to_owned()
            } else {
                call.tool.writes.clone().unwrap_or_default()
            }
        });
        let mut conn = crate::db::acquire(&self.state.pg)
            .await
            .map_err(|_| Stopped::Failed(vec!["Failed to get DB connection".into()]))?;
        // Spec 124 (R5): past the refusal limit, a call naming one of the
        // person's own things gets the limit's answer until the window passes.
        let personal: Vec<(reach::IdKind, Uuid)> = ids
            .known
            .iter()
            .filter(|(kind, _)| reach::is_personal(*kind))
            .copied()
            .collect();
        if !personal.is_empty()
            && crate::connection_refusals::over_limit(&mut conn, grant.user_id, chrono::Utc::now())
                .await
                .unwrap_or(false)
        {
            return Err(Stopped::Refused(
                crate::connection_refusals::RATE_LIMITED_MESSAGE.to_owned(),
            ));
        }
        let decision = async {
            let worlds = match reach::resolve(&mut conn, grant.user_id, &ids).await? {
                Ok(worlds) => worlds,
                Err(sent) => {
                    // Spec 124 (R4, R5): a job id that is not this person's
                    // (or nobody's) is answered as any id leading nowhere,
                    // and recorded.
                    if let Some((kind, _)) = personal.iter().find(|(_, id)| id.to_string() == sent)
                    {
                        let kind = match kind {
                            reach::IdKind::DndBeyondJob => {
                                crate::connection_refusals::Kind::DndBeyond
                            }
                            _ => crate::connection_refusals::Kind::LocalAi,
                        };
                        let _ = crate::connection_refusals::record(
                            &mut conn,
                            Some(grant.user_id),
                            kind,
                            "mcp.reach",
                        )
                        .await;
                    }
                    return Ok(
                        reach::decide(&grant, writes.as_deref(), &ids, Some(&sent), &[])
                            .map(|()| (Vec::new(), None)),
                    );
                }
            };
            let mut reached = Vec::with_capacity(worlds.len());
            for (world_id, sent) in worlds {
                let runs_world = actor_in_world_pg(&mut conn, grant.user_id, false, world_id)
                    .await
                    .role
                    .is_some_and(|role| role.runs_the_world());
                reached.push(Reached {
                    world_id,
                    sent,
                    capabilities: world_capabilities_pg(&mut conn, world_id).await?,
                    runs_world,
                });
            }
            let worlds: Vec<Uuid> = reached.iter().map(|r| r.world_id).collect();
            let gm_character = reached
                .iter()
                .filter(|r| r.runs_world)
                .filter_map(|r| grant.world(r.world_id))
                .find(|w| w.perspective == super::grant::Perspective::Character)
                .and_then(|w| w.actor_id);
            Ok::<_, sqlx::Error>(
                reach::decide(&grant, writes.as_deref(), &ids, None, &reached)
                    .and_then(|()| reach::game_master_only(&grant, &call.tool.name, &reached))
                    .map(|()| (worlds, gm_character)),
            )
        }
        .await
        .map_err(|_| Stopped::Failed(vec!["Failed to check what the call reaches".into()]))?;
        decision.map_err(|refused: Refused| Stopped::Refused(refused.message()))
    }

    async fn execute(&self, call: &Call<'_>, read_as: Option<Uuid>) -> Result<Value, Stopped> {
        let grant = call.grant;
        let request = async_graphql::Request::new(call.request.query.clone())
            .variables(async_graphql::Variables::from_json(Value::Object(
                call.request.variables.clone(),
            )))
            .data(AuthenticatedUser {
                user_id: grant.user_id,
                // The connection stands in for the session it is not.
                session_id: grant.connection_id,
                expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::minutes(5),
                is_admin: false,
                role: user_role(false).to_owned(),
                // `may_connect` has already refused a disabled account.
                disabled: false,
            })
            .data(McpCall {
                connection_id: grant.connection_id,
                user_id: grant.user_id,
                client_name: grant.client_name.clone(),
                tool: call.tool.name.clone(),
                writes: call.tool.writes.is_some(),
            })
            .data(ViewAsRequest::default())
            // Spec 127 US3: a tool call runs under the signed-in budgets.
            .data(crate::resilience::budgets::Budget::signed_in());
        let request = match &self.origin {
            Some(origin) => request.data(crate::graphql::assistants::PublicOrigin(origin.clone())),
            None => request,
        };
        let response = if let Some(character) = read_as {
            crate::auth::viewer::reading_as(character, self.schema.execute(request)).await
        } else {
            self.schema.execute(request).await
        };
        if !response.errors.is_empty() {
            return Err(Stopped::Failed(
                response.errors.into_iter().map(with_retry_after).collect(),
            ));
        }
        response
            .data
            .into_json()
            .map_err(|e| Stopped::Failed(vec![e.to_string()]))
    }

    async fn audit(&self, record: CallRecord<'_>) {
        let Ok(mut conn) = crate::db::acquire(&self.state.pg).await else {
            tracing::warn!("assistant call not audited: no DB connection");
            return;
        };
        if record_call(&mut conn, &record).await.is_err() {
            tracing::warn!("assistant call not audited");
        }
    }
}

/// Why a call did not answer with data.
enum Stopped {
    Refused(String),
    RateLimited(String),
    /// The schema's own errors, in its own words.
    Failed(Vec<String>),
}

impl Stopped {
    fn into_tool_error(self) -> ToolError {
        match self {
            Stopped::Refused(text) | Stopped::RateLimited(text) => ToolError::Refused(text),
            Stopped::Failed(messages) => ToolError::GraphQl(messages),
        }
    }
}

/// An error's words, and when to try again if it says (spec 112: an
/// assistant sees only the words, so a refusal's `retryAfterSeconds` is
/// put into them).
fn with_retry_after(e: async_graphql::ServerError) -> String {
    let retry = e
        .extensions
        .as_ref()
        .and_then(|x| x.get("retryAfterSeconds"))
        .and_then(|v| match v {
            async_graphql::Value::Number(n) => n.as_i64(),
            _ => None,
        });
    match retry {
        Some(seconds) => format!("{} (try again in {seconds} seconds)", e.message),
        None => e.message,
    }
}

/// The grant the bearer layer put on the HTTP request (T032).
fn grant_of(ctx: &RequestContext<RoleServer>) -> Option<McpGrant> {
    ctx.extensions
        .get::<axum::http::request::Parts>()?
        .extensions
        .get::<McpGrant>()
        .cloned()
}

#[async_trait]
impl<E> ToolExecutor for ThunderForgeExecutor<E>
where
    E: async_graphql::Executor + Send + Sync + 'static,
{
    async fn execute(
        &self,
        ctx: &RequestContext<RoleServer>,
        call: ToolCall<'_>,
    ) -> Result<Value, ToolError> {
        let Some(grant) = grant_of(ctx) else {
            return Err(ToolError::Refused(
                "refused: this request carries no assistant connection".into(),
            ));
        };
        self.run(Call {
            grant: &grant,
            tool: call.tool,
            arguments: call.arguments,
            request: call.request,
        })
        .await
    }

    /// Spec 121 (G7): a call the tool server refused before it came here (a
    /// tool outside the grant or unknown, arguments that build no request)
    /// is audited as refused, as ADR-121 says every call is. The name is the
    /// one sent, cut short: a probe stays visible without filling the table.
    async fn refused_early(
        &self,
        ctx: &RequestContext<RoleServer>,
        tool: &str,
        arguments: &serde_json::Map<String, Value>,
        _reason: &str,
    ) {
        let Some(grant) = grant_of(ctx) else {
            return;
        };
        let tool: String = tool.chars().take(AUDITED_NAME_CHARS).collect();
        let outcome = Outcome::Refused;
        // The same span and count as a call that ran (spec 107, R13).
        let span = tracing::info_span!(
            target: crate::telemetry::SPAN_TARGET,
            "mcp.tool_call",
            tool = %tool,
            outcome = outcome.as_str(),
        );
        if let Some(r) = crate::telemetry::instruments::recorders() {
            r.mcp_calls.add(
                1,
                &[opentelemetry::KeyValue::new("outcome", outcome.as_str())],
            );
        }
        let record = CallRecord {
            connection_id: grant.connection_id,
            tool: &tool,
            outcome,
            duration_ms: 0,
            bytes_in: serde_json::to_vec(arguments).map_or(0, |b| b.len()),
            bytes_out: 0,
        };
        tracing::Instrument::instrument(self.audit(record), span).await;
    }
}

/// The most of a tool's name an early refusal records (spec 121).
pub const AUDITED_NAME_CHARS: usize = 100;

/// A Game Master's character write answers with its content's id and
/// nothing more (research R6): the full result could carry what only a Game
/// Master sees about that character. The assistant re-reads as a player.
fn written_only(call: &Call<'_>, data: &Value) -> Value {
    let id = call
        .tool
        .writes
        .as_deref()
        .and_then(Kind::parse)
        .and_then(|kind| {
            content_ids(kind, &call.tool.name, data, call.arguments)
                .into_iter()
                .next()
        })
        .map(|id| Value::String(id.to_string()))
        .or_else(|| picture_job_id(call, data));
    serde_json::json!({ "id": id, "written": true })
}

/// Spec 112: a picture tool writes no content kind; its id is the job's,
/// which the assistant needs to follow and use the picture. A job says
/// nothing a player may not know: it is the requester's own.
fn picture_job_id(call: &Call<'_>, data: &Value) -> Option<Value> {
    (call.tool.scope == super::scopes::IMAGES_GENERATE)
        .then(|| data.get(&call.tool.name)?.get("id").cloned())
        .flatten()
}

#[cfg(test)]
#[path = "executor_tests.rs"]
mod tests;
