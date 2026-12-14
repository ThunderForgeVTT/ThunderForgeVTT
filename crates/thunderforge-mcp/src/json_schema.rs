//! GraphQL argument types to JSON Schema (research R3).
//!
//! | GraphQL | JSON Schema |
//! |---|---|
//! | `ID`, `String`, `UUID`, other custom scalars | `string` |
//! | `Int` | `integer` |
//! | `Float` | `number` |
//! | `Boolean` | `boolean` |
//! | enums | `string` with `enum` |
//! | input objects | nested `object`, recursing, with descriptions |
//! | lists | `array` |
//! | `JSON` | `object` |
//! | non-null without a default | listed in `required` |
//! | `Upload` | refused: the field cannot be a tool |
//!
//! Every tool also takes `max_bytes`. The result is compacted with
//! `mbr_mcp_core::schema::compact_value`, so no-op defaults go.

use std::fmt;

use async_graphql::parser::types::{
    BaseType, FieldDefinition, InputValueDefinition, Type, TypeKind,
};
use rmcp::model::JsonObject;
use serde_json::{Map, Value, json};

use crate::MAX_BYTES_ARGUMENT;
use crate::surface::SchemaIndex;

/// Why a field's arguments have no JSON Schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaError {
    /// An `Upload` sits at `path` (`file`, `input.files`); files do not
    /// travel through a tool call.
    Upload { path: String },
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Upload { path } => write!(f, "argument `{path}` is an Upload"),
        }
    }
}

impl std::error::Error for SchemaError {}

/// The input schema of a tool generated from `field`.
///
/// # Errors
///
/// [`SchemaError::Upload`] when any argument, or any field of an input
/// object it reaches, is an `Upload`.
pub fn field_input_schema(
    index: &SchemaIndex,
    field: &FieldDefinition,
) -> Result<JsonObject, SchemaError> {
    let args = field.arguments.iter().map(|a| &a.node);
    let mut schema = Value::Object(object_schema(index, args, "", &mut Vec::new())?);
    schema["properties"][MAX_BYTES_ARGUMENT] = json!({ "type": "integer" });
    mbr_mcp_core::schema::compact_value(&mut schema);
    match schema {
        Value::Object(map) => Ok(map),
        _ => unreachable!("an object schema stays an object"),
    }
}

/// `{"type":"object","properties":..,"required":..}` for a list of input
/// values (a field's arguments, or an input object's fields).
fn object_schema<'a>(
    index: &SchemaIndex,
    values: impl Iterator<Item = &'a InputValueDefinition>,
    path: &str,
    visiting: &mut Vec<String>,
) -> Result<Map<String, Value>, SchemaError> {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for value in values {
        let name = value.name.node.to_string();
        let here = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}.{name}")
        };
        let mut property = type_schema(index, &value.ty.node, &here, visiting)?;
        if let Some(description) = &value.description {
            property.insert(
                "description".into(),
                Value::String(description.node.clone()),
            );
        }
        if let Some(default) = &value.default_value
            && let Ok(default) = default.node.clone().into_json()
        {
            property.insert("default".into(), default);
        }
        if !value.ty.node.nullable && value.default_value.is_none() {
            required.push(Value::String(name.clone()));
        }
        properties.insert(name, Value::Object(property));
    }
    let mut schema = Map::new();
    schema.insert("type".into(), "object".into());
    schema.insert("properties".into(), Value::Object(properties));
    if !required.is_empty() {
        schema.insert("required".into(), Value::Array(required));
    }
    Ok(schema)
}

fn type_schema(
    index: &SchemaIndex,
    ty: &Type,
    path: &str,
    visiting: &mut Vec<String>,
) -> Result<Map<String, Value>, SchemaError> {
    let name = match &ty.base {
        BaseType::List(inner) => {
            let items = type_schema(index, inner, path, visiting)?;
            let mut schema = Map::new();
            schema.insert("type".into(), "array".into());
            schema.insert("items".into(), Value::Object(items));
            return Ok(schema);
        }
        BaseType::Named(name) => name.as_str(),
    };
    let plain = |ty: &str| {
        let mut schema = Map::new();
        schema.insert("type".into(), ty.into());
        schema
    };
    let builtin = match name {
        "Upload" => {
            return Err(SchemaError::Upload {
                path: path.to_owned(),
            });
        }
        "Int" => Some("integer"),
        "Float" => Some("number"),
        "Boolean" => Some("boolean"),
        "String" | "ID" => Some("string"),
        "JSON" => Some("object"),
        _ => None,
    };
    if let Some(builtin) = builtin {
        return Ok(plain(builtin));
    }
    let Some(definition) = index.get(name) else {
        return Ok(plain("string"));
    };
    let mut schema = match &definition.kind {
        TypeKind::Enum(e) => {
            let mut schema = plain("string");
            let values = e
                .values
                .iter()
                .map(|v| Value::String(v.node.value.node.to_string()))
                .collect();
            schema.insert("enum".into(), Value::Array(values));
            schema
        }
        TypeKind::InputObject(input) => {
            if visiting.iter().any(|v| v == name) {
                // A recursive input: describe the loop as an open object
                // rather than following it forever.
                plain("object")
            } else {
                visiting.push(name.to_owned());
                let schema =
                    object_schema(index, input.fields.iter().map(|f| &f.node), path, visiting);
                visiting.pop();
                schema?
            }
        }
        _ => plain("string"),
    };
    if let Some(description) = &definition.description {
        schema.insert(
            "description".into(),
            Value::String(description.node.clone()),
        );
    }
    Ok(schema)
}

#[cfg(test)]
#[path = "json_schema_tests.rs"]
mod tests;
