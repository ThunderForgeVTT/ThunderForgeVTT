//! T019: the rmcp handler, driven in process through rmcp's own client.

use super::*;
use crate::surface::McpSurface;
use crate::test_fixture::FIXTURE_SDL;
use mbr_mcp_testkit::duplex_client;
use rmcp::model::CallToolRequestParams;
use serde_json::{Value, json};
use std::sync::Mutex;

/// Answers from a table keyed by tool name, and records every call.
#[derive(Default)]
struct FakeExecutor {
    answers: Mutex<Vec<(String, Result<Value, ToolError>)>>,
    calls: Mutex<Vec<(String, String, Value)>>,
    /// Spec 121 (G7): what the handler refused before running, by name.
    refused: Mutex<Vec<(String, String)>>,
}

impl FakeExecutor {
    fn answer(self, tool: &str, answer: Result<Value, ToolError>) -> Self {
        self.answers.lock().unwrap().push((tool.into(), answer));
        self
    }
}

#[async_trait]
impl ToolExecutor for FakeExecutor {
    async fn execute(
        &self,
        _ctx: &RequestContext<RoleServer>,
        call: ToolCall<'_>,
    ) -> Result<Value, ToolError> {
        self.calls.lock().unwrap().push((
            call.tool.name.clone(),
            call.request.query.clone(),
            Value::Object(call.request.variables.clone()),
        ));
        self.answers
            .lock()
            .unwrap()
            .iter()
            .find(|(name, _)| *name == call.tool.name)
            .map(|(_, answer)| answer.clone())
            .unwrap_or_else(|| Ok(json!({})))
    }

    async fn refused_early(
        &self,
        _ctx: &RequestContext<RoleServer>,
        tool: &str,
        _arguments: &JsonObject,
        reason: &str,
    ) {
        self.refused
            .lock()
            .unwrap()
            .push((tool.to_owned(), reason.to_owned()));
    }
}

/// Hides the tools named.
struct Hide(&'static [&'static str]);

#[async_trait]
impl ToolFilter for Hide {
    async fn visible(&self, _ctx: &RequestContext<RoleServer>, tool: &ToolDescriptor) -> bool {
        !self.0.contains(&tool.name.as_str())
    }
}

struct Greeting;

#[async_trait]
impl InstructionsProvider for Greeting {
    async fn instructions(&self, _ctx: &RequestContext<RoleServer>) -> Option<String> {
        Some("Tools for Ada, via the test client.".into())
    }
}

fn surface() -> Arc<McpSurface> {
    Arc::new(McpSurface::from_sdl(FIXTURE_SDL).unwrap())
}

fn args(value: Value) -> serde_json::Map<String, Value> {
    let Value::Object(map) = value else {
        panic!("arguments are an object")
    };
    map
}

fn text_of(result: &rmcp::model::CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn tools_list_honours_the_filter() {
    let server = GraphQlToolServer::new(surface(), Arc::new(FakeExecutor::default()))
        .with_filter(Arc::new(Hide(&["createLoreEntry", "worldCount"])));
    let (client, task) = duplex_client(server).await.unwrap();
    let mut names: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["loreEntry", "recentEntries", "worldLoreEntries"]);
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn tools_are_described_and_annotated() {
    let server = GraphQlToolServer::new(surface(), Arc::new(FakeExecutor::default()));
    let (client, task) = duplex_client(server).await.unwrap();
    let tools = client.list_all_tools().await.unwrap();
    let find = |name: &str| tools.iter().find(|t| t.name == name).unwrap().clone();

    let read = find("worldLoreEntries");
    assert_eq!(
        read.description.as_deref(),
        Some("Lore entries in a world, newest first.\n\nScope: world:read.")
    );
    assert_eq!(read.input_schema["required"], json!(["worldId"]));
    assert_eq!(
        read.input_schema["properties"]["max_bytes"],
        json!({ "type": "integer" })
    );
    let read_ann = read.annotations.expect("queries are annotated");
    assert_eq!(read_ann.read_only_hint, Some(true));

    let write = find("createLoreEntry");
    let write_ann = write.annotations.expect("mutations are annotated");
    assert_eq!(write_ann.read_only_hint, Some(false));
    assert_eq!(write_ann.destructive_hint, Some(false));
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn a_call_runs_the_built_operation_and_returns_the_fields_data() {
    let executor = Arc::new(FakeExecutor::default().answer(
        "worldLoreEntries",
        Ok(json!({ "worldLoreEntries": { "nodes": [{ "id": "a", "title": "Hollowmere" }], "nextCursor": null } })),
    ));
    let server = GraphQlToolServer::new(surface(), executor.clone());
    let (client, task) = duplex_client(server).await.unwrap();
    let result = client
        .call_tool(
            CallToolRequestParams::new("worldLoreEntries")
                .with_arguments(args(json!({ "worldId": "w1", "max_bytes": 5000 }))),
        )
        .await
        .unwrap();
    assert_ne!(result.is_error, Some(true), "{}", text_of(&result));
    let body: Value = serde_json::from_str(&text_of(&result)).unwrap();
    assert_eq!(
        body,
        json!({ "nodes": [{ "id": "a", "title": "Hollowmere" }], "nextCursor": null })
    );

    let calls = executor.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "worldLoreEntries");
    assert!(
        calls[0].1.starts_with("query($worldId: UUID!)"),
        "{}",
        calls[0].1
    );
    assert_eq!(calls[0].2, json!({ "worldId": "w1" }));
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn an_executor_error_is_an_is_error_result() {
    let executor = Arc::new(
        FakeExecutor::default()
            .answer(
                "loreEntry",
                Err(ToolError::GraphQl(vec![
                    "Lore entry not found".into(),
                    "and another".into(),
                ])),
            )
            .answer(
                "worldCount",
                Err(ToolError::Refused(
                    "refused: rate limited; retry in 12s".into(),
                )),
            ),
    );
    let server = GraphQlToolServer::new(surface(), executor);
    let (client, task) = duplex_client(server).await.unwrap();

    let result = client
        .call_tool(
            CallToolRequestParams::new("loreEntry")
                .with_arguments(args(json!({ "loreEntryId": "x" }))),
        )
        .await
        .unwrap();
    assert_eq!(result.is_error, Some(true));
    assert_eq!(text_of(&result), "Lore entry not found; and another");

    let refused = client
        .call_tool(CallToolRequestParams::new("worldCount"))
        .await
        .unwrap();
    assert_eq!(refused.is_error, Some(true));
    assert_eq!(text_of(&refused), "refused: rate limited; retry in 12s");
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn bad_arguments_are_an_is_error_result_and_never_reach_the_executor() {
    let executor = Arc::new(FakeExecutor::default());
    let server = GraphQlToolServer::new(surface(), executor.clone());
    let (client, task) = duplex_client(server).await.unwrap();
    let result = client
        .call_tool(CallToolRequestParams::new("worldLoreEntries"))
        .await
        .unwrap();
    assert_eq!(result.is_error, Some(true));
    assert_eq!(text_of(&result), "missing required argument `worldId`");
    assert!(executor.calls.lock().unwrap().is_empty());
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn a_hidden_or_missing_tool_reads_the_same_unknown_tool() {
    let executor = Arc::new(FakeExecutor::default());
    let server = GraphQlToolServer::new(surface(), executor.clone())
        .with_filter(Arc::new(Hide(&["createLoreEntry"])));
    let (client, task) = duplex_client(server).await.unwrap();
    for name in ["createLoreEntry", "secretThing", "nothingAtAll"] {
        let result = client
            .call_tool(CallToolRequestParams::new(name))
            .await
            .unwrap();
        assert_eq!(result.is_error, Some(true));
        assert_eq!(text_of(&result), format!("unknown tool: {name}"));
    }
    assert!(executor.calls.lock().unwrap().is_empty());
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn output_over_max_bytes_is_cut_with_the_standard_footer() {
    let nodes: Vec<Value> = (0..100)
        .map(|i| json!({ "id": format!("entry-{i:03}"), "title": "x".repeat(40) }))
        .collect();
    let executor = Arc::new(FakeExecutor::default().answer(
        "worldLoreEntries",
        Ok(json!({ "worldLoreEntries": { "nodes": nodes, "nextCursor": "c2" } })),
    ));
    let server = GraphQlToolServer::new(surface(), executor);
    let (client, task) = duplex_client(server).await.unwrap();
    let result = client
        .call_tool(
            CallToolRequestParams::new("worldLoreEntries")
                .with_arguments(args(json!({ "worldId": "w", "max_bytes": 1000 }))),
        )
        .await
        .unwrap();
    assert_ne!(result.is_error, Some(true));
    let text = text_of(&result);
    let (body, footer) = text.rsplit_once('\n').expect("a footer line");
    assert!(
        footer.ends_with(" skipped: raise max_bytes or narrow the request]"),
        "{footer}"
    );
    assert!(body.len() <= 1000, "body is {} bytes", body.len());
    let kept: Value = serde_json::from_str(body).expect("what is kept is still JSON");
    let kept_nodes = kept["nodes"].as_array().unwrap();
    assert!(!kept_nodes.is_empty() && kept_nodes.len() < 100);
    assert_eq!(kept["nextCursor"], "c2");
    assert_eq!(
        footer,
        format!(
            "[{} skipped: raise max_bytes or narrow the request]",
            100 - kept_nodes.len()
        )
    );
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn output_within_budget_has_no_footer() {
    let executor =
        Arc::new(FakeExecutor::default().answer("worldCount", Ok(json!({ "worldCount": 3 }))));
    let server = GraphQlToolServer::new(surface(), executor);
    let (client, task) = duplex_client(server).await.unwrap();
    let result = client
        .call_tool(CallToolRequestParams::new("worldCount"))
        .await
        .unwrap();
    assert_eq!(text_of(&result), "3");
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn instructions_come_from_the_provider_and_tools_are_the_only_capability() {
    let server = GraphQlToolServer::new(surface(), Arc::new(FakeExecutor::default()))
        .with_instructions(Arc::new(Greeting))
        .with_implementation("thunderforge", "1.2.3");
    let (client, task) = duplex_client(server).await.unwrap();
    let info = client.peer_info().expect("initialized");
    assert_eq!(
        info.instructions.as_deref(),
        Some("Tools for Ada, via the test client.")
    );
    let server_info = info.server_info.clone().expect("server info");
    assert_eq!(server_info.name, "thunderforge");
    assert_eq!(server_info.version, "1.2.3");
    assert!(info.capabilities.tools.is_some());
    assert!(info.capabilities.resources.is_none());
    assert!(info.capabilities.prompts.is_none());
    client.cancel().await.unwrap();
    task.await.unwrap();
}

#[test]
fn render_within_keeps_small_values_whole() {
    let (text, skipped) = render_within(&json!({ "a": 1 }), 100);
    assert_eq!(text, r#"{"a":1}"#);
    assert_eq!(skipped, 0);
}

#[test]
fn render_within_cuts_a_top_level_list() {
    let value = Value::Array((0..50).map(|i| json!(i * 1000)).collect());
    let (text, skipped) = render_within(&value, 40);
    assert!(text.len() <= 40, "{text}");
    let kept: Vec<i64> = serde_json::from_str(&text).unwrap();
    assert_eq!(kept.len() + skipped, 50);
    assert_eq!(kept[..2], [0, 1000]);
}

/// A write's answer cut short keeps its `id`, and stays JSON.
#[test]
fn render_within_keeps_an_objects_id_and_whole_fields() {
    let value = json!({
        "aiAssisted": { "client": "Claude Code", "firstAt": "2026-12-15T19:12:06Z" },
        "content": "x".repeat(500),
        "id": "01a27b1e-f055-7b01-84cb-8e07e66dbf7e",
        "title": "The Cracked Cauldron",
    });
    let (text, skipped) = render_within(&value, 120);
    assert!(text.len() <= 120, "{text}");
    let kept: serde_json::Map<String, Value> = serde_json::from_str(&text).expect("still JSON");
    assert_eq!(kept["id"], value["id"]);
    assert_eq!(kept["title"], value["title"]);
    assert!(!kept.contains_key("content"));
    assert_eq!(kept.len() + skipped, 4);
}

#[test]
fn render_within_cuts_an_oversized_scalar() {
    let (text, skipped) = render_within(&json!("é".repeat(100)), 21);
    assert!(text.len() <= 21);
    assert_eq!(skipped, 1);
}

/// Spec 121 (G1): a mutation is destructive only when the service marks it,
/// and a read never is.
#[tokio::test]
async fn mutations_are_destructive_only_when_marked() {
    let mut marked = McpSurface::from_sdl(FIXTURE_SDL).unwrap();
    marked
        .mark_destructive(|tool| tool.name == "createLoreEntry" || tool.name == "worldLoreEntries");
    let marked = Arc::new(marked);
    for (surface, expected) in [(surface(), false), (marked, true)] {
        let server = GraphQlToolServer::new(surface, Arc::new(FakeExecutor::default()));
        let (client, task) = duplex_client(server).await.unwrap();
        let tools = client.list_all_tools().await.unwrap();
        let find = |name: &str| tools.iter().find(|t| t.name == name).unwrap().clone();
        let write = find("createLoreEntry").annotations.unwrap();
        assert_eq!(write.read_only_hint, Some(false));
        assert_eq!(write.destructive_hint, Some(expected));
        // A read asked to be destructive stays a read.
        let read = find("worldLoreEntries").annotations.unwrap();
        assert_eq!(read.read_only_hint, Some(true));
        assert_ne!(read.destructive_hint, Some(true));
        client.cancel().await.unwrap();
        task.await.unwrap();
    }
}

/// Spec 121 (G7): every refusal before the executor runs is reported to it,
/// so it can be audited, and the caller's answer is unchanged.
#[tokio::test]
async fn early_refusals_reach_the_executor_s_hook() {
    let executor = Arc::new(FakeExecutor::default());
    let server = GraphQlToolServer::new(surface(), executor.clone())
        .with_filter(Arc::new(Hide(&["createLoreEntry"])));
    let (client, task) = duplex_client(server).await.unwrap();
    for name in ["createLoreEntry", "noSuchTool"] {
        let result = client
            .call_tool(CallToolRequestParams::new(name))
            .await
            .unwrap();
        assert_eq!(result.is_error, Some(true));
        assert_eq!(text_of(&result), format!("unknown tool: {name}"));
    }
    let result = client
        .call_tool(
            CallToolRequestParams::new("worldLoreEntries")
                .with_arguments(args(json!({ "worldId": "w", "colour": "red" }))),
        )
        .await
        .unwrap();
    assert_eq!(result.is_error, Some(true));
    let refused = executor.refused.lock().unwrap().clone();
    let names: Vec<&str> = refused.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["createLoreEntry", "noSuchTool", "worldLoreEntries"]);
    assert_eq!(refused[2].1, text_of(&result));
    assert!(executor.calls.lock().unwrap().is_empty());
    client.cancel().await.unwrap();
    task.await.unwrap();
}
