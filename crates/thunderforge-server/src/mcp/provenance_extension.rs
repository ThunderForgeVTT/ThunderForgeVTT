//! A person's own edit to assisted content joins its tag (spec 107 US2,
//! FR-010): "AI-assisted, edited by <person>".
//!
//! An async-graphql extension on every request. When a root mutation that an
//! `@mcp(writes:)` tag names succeeds outside an assistant's call, the
//! person who made it is added to the content's editors, if the content
//! carries the tag at all. Which mutations count is read from the schema's
//! own tags (the registry's `@mcp(writes:)`), so tagging a new write needs no
//! change here.

use std::sync::{Arc, Mutex};

use async_graphql::extensions::{
    Extension, ExtensionContext, ExtensionFactory, NextPrepareRequest, NextResolve, ResolveInfo,
};
use async_graphql::{Request, ServerResult, Value, Variables};
use thunderforge_mcp::directive::DIRECTIVE_NAME;

use super::grant::McpCall;
use super::provenance::{Kind, content_ids, record_human_edit_pg};
use crate::auth_middleware::AuthenticatedUser;
use crate::state::AppState;

/// The factory registered on the schema.
#[derive(Default)]
pub struct HumanEdits;

impl ExtensionFactory for HumanEdits {
    fn create(&self) -> Arc<dyn Extension> {
        Arc::new(HumanEditsExtension {
            variables: Mutex::new(Variables::default()),
        })
    }
}

struct HumanEditsExtension {
    variables: Mutex<Variables>,
}

/// What a root mutation's `@mcp(writes:)` says it writes, if anything.
fn writes_of(
    registry: &async_graphql::registry::Registry,
    mutation: &str,
    field: &str,
) -> Option<Kind> {
    let field = registry.types.get(mutation)?.field_by_name(field)?;
    let tag = field
        .directive_invocations
        .iter()
        .find(|d| d.name == DIRECTIVE_NAME)?;
    match tag.args.get("writes")? {
        Value::String(kind) => Kind::parse(kind),
        _ => None,
    }
}

#[async_trait::async_trait]
impl Extension for HumanEditsExtension {
    async fn prepare_request(
        &self,
        ctx: &ExtensionContext<'_>,
        request: Request,
        next: NextPrepareRequest<'_>,
    ) -> ServerResult<Request> {
        if let Ok(mut variables) = self.variables.lock() {
            *variables = request.variables.clone();
        }
        next.run(ctx, request).await
    }

    async fn resolve(
        &self,
        ctx: &ExtensionContext<'_>,
        info: ResolveInfo<'_>,
        next: NextResolve<'_>,
    ) -> ServerResult<Option<Value>> {
        let registry = &ctx.schema_env.registry;
        let at_mutation_root = info.path_node.parent.is_none()
            && registry.mutation_type.as_deref() == Some(info.parent_type);
        if !at_mutation_root || ctx.data_opt::<McpCall>().is_some() {
            return next.run(ctx, info).await;
        }
        let Some(kind) = writes_of(registry, info.parent_type, info.name) else {
            return next.run(ctx, info).await;
        };
        let name = info.name.to_owned();
        let arguments = self.arguments(&info);
        let result = next.run(ctx, info).await?;

        let (Some(user), Some(state)) = (
            ctx.data_opt::<AuthenticatedUser>(),
            ctx.data_opt::<AppState>(),
        ) else {
            return Ok(result);
        };
        let data = serde_json::json!({
            &name: result.clone().and_then(|v| v.into_json().ok()),
        });
        let written = content_ids(kind, &name, &data, &arguments);
        if !written.is_empty() {
            let editor = user.user_id;
            if let Ok(mut conn) = crate::db::acquire(&state.pg).await {
                for content in written {
                    let recorded = record_human_edit_pg(&mut conn, kind, content, editor).await;
                    if recorded.is_err() {
                        tracing::warn!(field = %name, "a person's edit to assisted content was not recorded");
                    }
                }
            }
        }
        Ok(result)
    }
}

impl HumanEditsExtension {
    /// The field's arguments as JSON, variables resolved.
    fn arguments(&self, info: &ResolveInfo<'_>) -> serde_json::Map<String, serde_json::Value> {
        let variables = self.variables.lock().map(|v| v.clone()).unwrap_or_default();
        info.field
            .arguments
            .iter()
            .filter_map(|(name, value)| {
                let value = value
                    .node
                    .clone()
                    .into_const_with(|var| variables.get(&var).cloned().ok_or(()))
                    .ok()?
                    .into_json()
                    .ok()?;
                Some((name.node.to_string(), value))
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "provenance_extension_tests.rs"]
mod tests;
