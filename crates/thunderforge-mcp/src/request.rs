//! One GraphQL operation, built from a tool and the JSON arguments a client
//! sent.
//!
//! Only the arguments sent are declared as variables, in the field's own
//! order, so an omitted optional argument takes the schema's default.
//! `max_bytes` belongs to the tool, not the field, and is dropped here.

use std::fmt;

use rmcp::model::JsonObject;
use serde_json::Value;

use crate::MAX_BYTES_ARGUMENT;
use crate::surface::ToolDescriptor;

/// A GraphQL request ready to execute: an anonymous operation and its
/// variables.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphQlRequest {
    pub query: String,
    pub variables: JsonObject,
}

/// Why a call's arguments do not make a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    /// A required argument is absent or `null`.
    MissingArgument(String),
    /// An argument the field does not have.
    UnknownArgument(String),
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingArgument(name) => write!(f, "missing required argument `{name}`"),
            Self::UnknownArgument(name) => write!(f, "unknown argument `{name}`"),
        }
    }
}

impl std::error::Error for RequestError {}

/// Builds `query($worldId: UUID!) { worldLoreEntries(worldId: $worldId) { .. } }`
/// (or `mutation(..)`) for `tool` from `arguments`.
///
/// # Errors
///
/// [`RequestError`] when a required argument is missing or an unknown one
/// is sent. Values are not type-checked here; GraphQL does that, in the
/// service's own wording.
pub fn build_request(
    tool: &ToolDescriptor,
    arguments: &JsonObject,
) -> Result<GraphQlRequest, RequestError> {
    if let Some(unknown) = arguments
        .keys()
        .find(|k| k.as_str() != MAX_BYTES_ARGUMENT && tool.argument(k).is_none())
    {
        return Err(RequestError::UnknownArgument(unknown.clone()));
    }
    let mut declarations = Vec::new();
    let mut uses = Vec::new();
    let mut variables = JsonObject::new();
    for argument in &tool.arguments {
        match arguments.get(&argument.name) {
            None | Some(Value::Null) if argument.required => {
                return Err(RequestError::MissingArgument(argument.name.clone()));
            }
            None => {}
            Some(value) => {
                declarations.push(format!("${}: {}", argument.name, argument.graphql_type));
                uses.push(format!("{0}: ${0}", argument.name));
                variables.insert(argument.name.clone(), value.clone());
            }
        }
    }
    let mut query = tool.operation.keyword().to_owned();
    if !declarations.is_empty() {
        query.push_str(&format!("({})", declarations.join(", ")));
    }
    query.push_str(" { ");
    query.push_str(&tool.name);
    if !uses.is_empty() {
        query.push_str(&format!("({})", uses.join(", ")));
    }
    if let Some(selection) = &tool.selection {
        query.push(' ');
        query.push_str(selection);
    }
    query.push_str(" }");
    Ok(GraphQlRequest { query, variables })
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
