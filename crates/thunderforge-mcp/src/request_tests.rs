//! T018: one GraphQL operation and its variables, from a tool and JSON
//! arguments.

use super::*;
use crate::surface::McpSurface;
use crate::test_fixture::FIXTURE_SDL;
use serde_json::{Value, json};

fn build(tool: &str, args: Value) -> Result<GraphQlRequest, RequestError> {
    let surface = McpSurface::from_sdl(FIXTURE_SDL).unwrap();
    let Value::Object(args) = args else {
        panic!("arguments are an object")
    };
    build_request(surface.tool(tool).unwrap(), &args)
}

#[test]
fn a_query_with_one_argument() {
    let request = build(
        "worldLoreEntries",
        json!({ "worldId": "7f000000-0000-0000-0000-000000000001" }),
    )
    .unwrap();
    assert_eq!(
        request.query,
        "query($worldId: UUID!) { worldLoreEntries(worldId: $worldId) \
         { nodes { id title kind tags } nextCursor } }"
    );
    assert_eq!(
        Value::Object(request.variables),
        json!({ "worldId": "7f000000-0000-0000-0000-000000000001" })
    );
}

#[test]
fn optional_arguments_are_declared_only_when_sent_in_field_order() {
    let request = build(
        "worldLoreEntries",
        json!({ "first": 5, "worldId": "w", "after": "c1" }),
    )
    .unwrap();
    assert_eq!(
        request.query,
        "query($worldId: UUID!, $after: String, $first: Int) \
         { worldLoreEntries(worldId: $worldId, after: $after, first: $first) \
         { nodes { id title kind tags } nextCursor } }"
    );
    assert_eq!(
        Value::Object(request.variables),
        json!({ "worldId": "w", "after": "c1", "first": 5 })
    );
}

#[test]
fn max_bytes_is_not_a_graphql_argument() {
    let request = build(
        "worldLoreEntries",
        json!({ "worldId": "w", "max_bytes": 900 }),
    )
    .unwrap();
    assert!(!request.query.contains("max_bytes"));
    assert!(!request.variables.contains_key("max_bytes"));
}

#[test]
fn mutations_use_mutation() {
    let request = build(
        "createLoreEntry",
        json!({ "worldId": "w", "input": { "title": "Hollowmere", "tags": ["town"] } }),
    )
    .unwrap();
    assert_eq!(
        request.query,
        "mutation($worldId: UUID!, $input: LoreEntryInput!) \
         { createLoreEntry(worldId: $worldId, input: $input) \
         { id title kind tags world { id name } author { id displayName } \
         revisions { id body } } }"
    );
    assert_eq!(
        request.variables["input"],
        json!({ "title": "Hollowmere", "tags": ["town"] })
    );
}

#[test]
fn a_scalar_field_without_arguments() {
    let request = build("worldCount", json!({})).unwrap();
    assert_eq!(request.query, "query { worldCount }");
    assert!(request.variables.is_empty());
}

#[test]
fn a_missing_required_argument_is_refused() {
    assert_eq!(
        build("worldLoreEntries", json!({})).unwrap_err(),
        RequestError::MissingArgument("worldId".into())
    );
    assert_eq!(
        build("worldLoreEntries", json!({ "worldId": null })).unwrap_err(),
        RequestError::MissingArgument("worldId".into())
    );
}

#[test]
fn an_unknown_argument_is_refused() {
    assert_eq!(
        build("worldLoreEntries", json!({ "worldId": "w", "nope": 1 })).unwrap_err(),
        RequestError::UnknownArgument("nope".into())
    );
}

#[test]
fn errors_read_as_plain_sentences() {
    assert_eq!(
        RequestError::MissingArgument("worldId".into()).to_string(),
        "missing required argument `worldId`"
    );
    assert_eq!(
        RequestError::UnknownArgument("nope".into()).to_string(),
        "unknown argument `nope`"
    );
}
