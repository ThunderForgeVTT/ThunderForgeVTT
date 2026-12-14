//! T016: GraphQL argument types map to JSON Schema per research R3.

use super::*;
use crate::surface::{OperationKind, SchemaIndex};
use crate::test_fixture::{FIXTURE_SDL, fixture_with};
use serde_json::{Value, json};

fn schema_of(sdl: &str, op: OperationKind, field: &str) -> Result<Value, SchemaError> {
    let index = SchemaIndex::parse(sdl).expect("sdl parses");
    let field = index.root_field(op, field).expect("field exists");
    field_input_schema(&index, field).map(Value::Object)
}

fn walk(value: &Value, visit: &mut impl FnMut(&serde_json::Map<String, Value>)) {
    match value {
        Value::Object(map) => {
            visit(map);
            map.values().for_each(|v| walk(v, visit));
        }
        Value::Array(items) => items.iter().for_each(|v| walk(v, visit)),
        _ => {}
    }
}

#[test]
fn scalars_lists_defaults_and_descriptions() {
    let schema = schema_of(FIXTURE_SDL, OperationKind::Query, "worldLoreEntries").unwrap();
    assert_eq!(
        schema,
        json!({
            "type": "object",
            "properties": {
                "worldId": { "type": "string", "description": "The world." },
                "after": { "type": "string" },
                "first": { "type": "integer", "default": 20 },
                "includeArchived": { "type": "boolean" },
                "max_bytes": { "type": "integer" }
            },
            "required": ["worldId"]
        })
    );
}

#[test]
fn booleans_and_floats() {
    let schema = schema_of(FIXTURE_SDL, OperationKind::Mutation, "setFlag").unwrap();
    assert_eq!(schema["properties"]["on"], json!({ "type": "boolean" }));
    assert_eq!(schema["properties"]["ratio"], json!({ "type": "number" }));
    assert_eq!(schema["required"], json!(["on"]));
}

#[test]
fn nested_inputs_enums_lists_and_json() {
    let schema = schema_of(FIXTURE_SDL, OperationKind::Mutation, "createLoreEntry").unwrap();
    assert_eq!(schema["required"], json!(["worldId", "input"]));
    assert_eq!(
        schema["properties"]["input"],
        json!({
            "type": "object",
            "properties": {
                "title": { "type": "string", "description": "The entry's title." },
                "body": { "type": "string" },
                "kind": {
                    "type": "string",
                    "enum": ["PLACE", "PERSON", "THING"],
                    "description": "A kind of lore entry."
                },
                "tags": { "type": "array", "items": { "type": "string" } },
                "position": {
                    "type": "object",
                    "properties": {
                        "x": { "type": "number" },
                        "y": { "type": "number" }
                    },
                    "required": ["x", "y"]
                },
                "extra": { "type": "object" }
            },
            "required": ["title"]
        })
    );
}

#[test]
fn a_field_without_arguments_takes_only_max_bytes() {
    let schema = schema_of(FIXTURE_SDL, OperationKind::Query, "worldCount").unwrap();
    assert_eq!(
        schema,
        json!({ "type": "object", "properties": { "max_bytes": { "type": "integer" } } })
    );
}

#[test]
fn an_upload_argument_makes_the_field_unexposable() {
    let err = schema_of(FIXTURE_SDL, OperationKind::Mutation, "uploadMap").unwrap_err();
    assert_eq!(
        err,
        SchemaError::Upload {
            path: "file".into()
        }
    );
}

#[test]
fn an_upload_inside_an_input_object_is_found_too() {
    let sdl = fixture_with("", "  attach(input: AttachInput!): Boolean!")
        + "\ninput AttachInput { name: String!, files: [Upload!]! }\n";
    let err = schema_of(&sdl, OperationKind::Mutation, "attach").unwrap_err();
    assert_eq!(
        err,
        SchemaError::Upload {
            path: "input.files".into()
        }
    );
}

#[test]
fn a_recursive_input_stops_instead_of_looping() {
    let sdl = fixture_with("  tree(root: NodeInput!): Int", "")
        + "\ninput NodeInput { name: String!, children: [NodeInput!] }\n";
    let schema = schema_of(&sdl, OperationKind::Query, "tree").unwrap();
    let children = &schema["properties"]["root"]["properties"]["children"];
    assert_eq!(children["type"], "array");
    assert_eq!(children["items"]["type"], "object");
}

#[test]
fn the_output_is_compacted() {
    for (op, field) in [
        (OperationKind::Query, "worldLoreEntries"),
        (OperationKind::Mutation, "createLoreEntry"),
        (OperationKind::Mutation, "setFlag"),
    ] {
        let schema = schema_of(FIXTURE_SDL, op, field).unwrap();
        walk(&schema, &mut |map| {
            assert!(!map.contains_key("$schema"), "{field}: $schema left in");
            if let Some(ty) = map.get("type") {
                assert!(ty.is_string(), "{field}: type unions left in: {ty}");
            }
            if let Some(default) = map.get("default") {
                assert!(
                    !matches!(default, Value::Null | Value::Bool(false)) && default != &json!([]),
                    "{field}: a no-op default left in"
                );
            }
        });
    }
}
