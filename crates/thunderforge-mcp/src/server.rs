//! `GraphQlToolServer`, the rmcp `ServerHandler` over a [`McpSurface`].
//!
//! The handler knows nothing about who is calling. Three traits supply that,
//! each handed the rmcp request context (whose extensions carry the HTTP
//! request parts, and with them whatever the auth layer stored):
//!
//! - [`ToolFilter`] decides which tools a connection sees, in `tools/list`
//!   and again on every call. A hidden tool and a missing one read the same.
//! - [`ToolExecutor`] runs the built GraphQL operation.
//! - [`InstructionsProvider`] writes the `instructions` of `initialize`.
//!
//! Results are the JSON of `data.<field>`, cut to the call's `max_bytes`
//! (default [`crate::DEFAULT_MAX_BYTES`]) with the standard footer. Refusals
//! and GraphQL errors are `isError` results, never protocol errors, so the
//! model can read them.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use mbr_mcp_core::budget::Budget;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeRequestParams, InitializeResult, JsonObject, ListToolsResult, PaginatedRequestParams,
    ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::Value;

use crate::request::{GraphQlRequest, build_request};
use crate::surface::{McpSurface, ToolDescriptor};
use crate::{DEFAULT_MAX_BYTES, MAX_BYTES_ARGUMENT};

/// Why a call produced no data. Every variant becomes an `isError` result
/// whose text is the [`Display`](fmt::Display) form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    /// Refused before running (rate limit, reach, capability). The text is
    /// shown as is, so write it as the caller should read it.
    Refused(String),
    /// GraphQL errors, in the service's own wording; joined with `; `.
    GraphQl(Vec<String>),
    /// Anything else that went wrong.
    Failed(String),
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(text) | Self::Failed(text) => f.write_str(text),
            Self::GraphQl(messages) => f.write_str(&messages.join("; ")),
        }
    }
}

impl std::error::Error for ToolError {}

/// One call, ready to execute.
#[derive(Debug, Clone)]
pub struct ToolCall<'a> {
    pub tool: &'a ToolDescriptor,
    /// The arguments as the client sent them, `max_bytes` included.
    pub arguments: &'a JsonObject,
    /// The operation and variables built from them.
    pub request: GraphQlRequest,
}

/// Runs a tool's GraphQL operation.
#[async_trait]
pub trait ToolExecutor: Send + Sync + 'static {
    /// Executes `call.request` and returns the response's `data`. The
    /// handler answers with `data.<tool name>` when `data` has that key, and
    /// with the whole value otherwise.
    async fn execute(
        &self,
        ctx: &RequestContext<RoleServer>,
        call: ToolCall<'_>,
    ) -> Result<Value, ToolError>;

    /// A call the handler refused before [`execute`](Self::execute) could
    /// run: a tool hidden from this connection or unknown, or arguments that
    /// build no request. `tool` is the name as sent and `reason` the text
    /// the caller got. Nothing by default; a service that audits every call
    /// records it here (spec 121, G7).
    async fn refused_early(
        &self,
        _ctx: &RequestContext<RoleServer>,
        _tool: &str,
        _arguments: &JsonObject,
        _reason: &str,
    ) {
    }
}

/// Which tools a connection may see and call.
#[async_trait]
pub trait ToolFilter: Send + Sync + 'static {
    async fn visible(&self, ctx: &RequestContext<RoleServer>, tool: &ToolDescriptor) -> bool;
}

/// Every tool is visible: the default filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct AllTools;

#[async_trait]
impl ToolFilter for AllTools {
    async fn visible(&self, _ctx: &RequestContext<RoleServer>, _tool: &ToolDescriptor) -> bool {
        true
    }
}

/// The `instructions` a connection gets in `initialize`.
#[async_trait]
pub trait InstructionsProvider: Send + Sync + 'static {
    async fn instructions(&self, ctx: &RequestContext<RoleServer>) -> Option<String>;
}

/// Serves a surface's tools. Cheap to clone, so one can be built per
/// streamable-HTTP session.
#[derive(Clone)]
pub struct GraphQlToolServer {
    surface: Arc<McpSurface>,
    executor: Arc<dyn ToolExecutor>,
    filter: Arc<dyn ToolFilter>,
    instructions: Option<Arc<dyn InstructionsProvider>>,
    implementation: Implementation,
    default_max_bytes: usize,
}

impl fmt::Debug for GraphQlToolServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphQlToolServer")
            .field("tools", &self.surface.tools().len())
            .field("implementation", &self.implementation.name)
            .field("default_max_bytes", &self.default_max_bytes)
            .finish_non_exhaustive()
    }
}

impl GraphQlToolServer {
    /// Every tool visible, no instructions, this crate's name and version,
    /// and a 40 000-byte default budget.
    #[must_use]
    pub fn new(surface: Arc<McpSurface>, executor: Arc<dyn ToolExecutor>) -> Self {
        Self {
            surface,
            executor,
            filter: Arc::new(AllTools),
            instructions: None,
            implementation: Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
            default_max_bytes: DEFAULT_MAX_BYTES,
        }
    }

    #[must_use]
    pub fn with_filter(mut self, filter: Arc<dyn ToolFilter>) -> Self {
        self.filter = filter;
        self
    }

    #[must_use]
    pub fn with_instructions(mut self, provider: Arc<dyn InstructionsProvider>) -> Self {
        self.instructions = Some(provider);
        self
    }

    /// The `serverInfo` name and version.
    #[must_use]
    pub fn with_implementation(
        mut self,
        name: impl Into<String>,
        version: impl Into<String>,
    ) -> Self {
        self.implementation = Implementation::new(name, version);
        self
    }

    /// The budget of a call that sends no `max_bytes`.
    #[must_use]
    pub const fn with_default_max_bytes(mut self, bytes: usize) -> Self {
        self.default_max_bytes = bytes;
        self
    }

    #[must_use]
    pub fn surface(&self) -> &McpSurface {
        &self.surface
    }

    async fn call(
        &self,
        request: CallToolRequestParams,
        ctx: &RequestContext<RoleServer>,
    ) -> CallToolResult {
        let name = request.name.as_ref();
        let arguments = request.arguments.unwrap_or_default();
        let tool = match self.surface.tool(name) {
            Some(tool) if self.filter.visible(ctx, tool).await => tool,
            _ => {
                let reason = format!("unknown tool: {name}");
                self.executor
                    .refused_early(ctx, name, &arguments, &reason)
                    .await;
                return failed(reason);
            }
        };
        let max_bytes = arguments
            .get(MAX_BYTES_ARGUMENT)
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok());
        let graphql = match build_request(tool, &arguments) {
            Ok(graphql) => graphql,
            Err(e) => {
                let reason = e.to_string();
                self.executor
                    .refused_early(ctx, name, &arguments, &reason)
                    .await;
                return failed(reason);
            }
        };
        let call = ToolCall {
            tool,
            arguments: &arguments,
            request: graphql,
        };
        match self.executor.execute(ctx, call).await {
            Err(e) => failed(e.to_string()),
            Ok(data) => {
                let value = match data {
                    Value::Object(mut map) if map.contains_key(&tool.name) => {
                        map.remove(&tool.name).unwrap_or(Value::Null)
                    }
                    other => other,
                };
                let limit = Budget::resolve(max_bytes, self.default_max_bytes);
                let (mut text, skipped) = render_within(&value, limit);
                if let Some(footer) = footer(skipped) {
                    text.push('\n');
                    text.push_str(&footer);
                }
                CallToolResult::success(vec![ContentBlock::text(text)])
            }
        }
    }
}

fn failed(text: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(text)])
}

/// The standard `[N skipped: raise max_bytes or narrow the request]`.
fn footer(skipped: usize) -> Option<String> {
    let mut budget = Budget::new(0);
    (0..skipped).for_each(|_| budget.note_skipped());
    budget.footer()
}

/// `value` as compact JSON in at most `limit` bytes, and how many items
/// were left out.
///
/// What is cut, in order of preference:
/// - a top-level list keeps its leading items;
/// - an object keeps every other property and cuts its largest list (so a
///   page keeps its cursor and as many nodes as fit);
/// - anything else is cut at a character boundary, and counts as one item.
#[must_use]
pub fn render_within(value: &Value, limit: usize) -> (String, usize) {
    let whole = value.to_string();
    if whole.len() <= limit {
        return (whole, 0);
    }
    match value {
        Value::Array(items) => {
            let (kept, skipped) = fit_items(items, limit.saturating_sub(2));
            return (Value::Array(kept).to_string(), skipped);
        }
        Value::Object(map) => {
            let largest = map
                .iter()
                .filter_map(|(k, v)| v.as_array().map(|items| (k, items)))
                .max_by_key(|(_, items)| items.iter().map(|i| i.to_string().len()).sum::<usize>());
            if let Some((key, items)) = largest {
                let mut rest = map.clone();
                rest.insert(key.clone(), Value::Array(Vec::new()));
                let base = Value::Object(rest.clone()).to_string().len();
                if base <= limit {
                    let (kept, skipped) = fit_items(items, limit - base);
                    rest.insert(key.clone(), Value::Array(kept));
                    return (Value::Object(rest).to_string(), skipped);
                }
            }
            if let Some(fitted) = fit_fields(map, limit) {
                return fitted;
            }
        }
        _ => {}
    }
    let mut end = limit.min(whole.len());
    while !whole.is_char_boundary(end) {
        end -= 1;
    }
    (whole[..end].to_owned(), 1)
}

/// An object cut to whole fields: `id` first, then the smallest, so what
/// comes back is still JSON and still says which thing it is (a write's
/// answer cut short kept `aiAssisted` and lost `id`). `None` when not even
/// one field fits.
fn fit_fields(map: &serde_json::Map<String, Value>, limit: usize) -> Option<(String, usize)> {
    let mut fields: Vec<(&String, &Value, usize)> = map
        .iter()
        .map(|(k, v)| (k, v, v.to_string().len()))
        .collect();
    fields.sort_by_key(|(k, _, len)| (k.as_str() != "id", *len));
    let mut kept = serde_json::Map::new();
    let mut skipped = 0;
    for (key, value, _) in fields {
        kept.insert(key.clone(), value.clone());
        if Value::Object(kept.clone()).to_string().len() > limit {
            kept.remove(key);
            skipped += 1;
        }
    }
    (!kept.is_empty()).then(|| (Value::Object(kept).to_string(), skipped))
}

/// The leading `items` whose JSON, comma-separated, fits in `room` bytes.
fn fit_items(items: &[Value], room: usize) -> (Vec<Value>, usize) {
    let mut budget = Budget::new(room);
    let mut kept = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let separator = usize::from(!kept.is_empty());
        if budget.try_spend(item.to_string().len() + separator) {
            kept.push(item.clone());
        } else {
            // The refusal counted this item; the rest go too, so what is
            // kept stays a prefix.
            (i + 1..items.len()).for_each(|_| budget.note_skipped());
            break;
        }
    }
    (kept, budget.skipped())
}

impl ServerHandler for GraphQlToolServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(self.implementation.clone())
    }

    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        context.peer.set_peer_info(request.clone());
        let mut result = self.negotiate_initialize(&request)?;
        if let Some(provider) = &self.instructions {
            result.instructions = provider.instructions(&context).await;
        }
        Ok(result)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut tools = Vec::new();
        for tool in self.surface.tools() {
            if self.filter.visible(&context, tool).await {
                tools.push(tool.to_tool());
            }
        }
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        Ok(self.call(request, &context).await.into())
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
