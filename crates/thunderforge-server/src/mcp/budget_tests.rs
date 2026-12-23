//! Spec 127 T033: every MCP tool's operation, as the executor builds it,
//! fits the signed-in GraphQL budget an assistant's call runs under.

use async_graphql::{EmptySubscription, Schema};
use thunderforge_mcp::McpSurface;

use crate::graphql::{MutationRoot, QueryRoot};
use crate::resilience::budgets::{Budget, literal_nesting, measure};

#[test]
fn every_tool_fits_the_signed_in_budget() {
    let schema = Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .finish();
    let sdl = schema.sdl();
    let names = crate::mcp::mount::tool_names(&sdl).expect("tools");
    let surface = McpSurface::from_sdl(&sdl).expect("surface");
    let budget = Budget::signed_in();
    let mut over = Vec::new();
    let mut worst = (0u32, 0u64, 0u64, 0u32);
    for name in &names {
        let tool = surface.tool(name).expect("a tool");
        let arguments: serde_json::Map<String, serde_json::Value> = tool
            .arguments
            .iter()
            .filter(|a| a.required)
            .map(|a| (a.name.clone(), serde_json::Value::String("x".into())))
            .collect();
        let request = thunderforge_mcp::build_request(tool, &arguments).expect("builds");
        let doc = async_graphql::parser::parse_query(&request.query).expect("parses");
        let m = measure(&doc);
        let nest = literal_nesting(&request.query);
        worst = (
            worst.0.max(m.depth),
            worst.1.max(m.fields),
            worst.2.max(m.aliases),
            worst.3.max(nest),
        );
        if m.depth > budget.depth
            || m.fields > budget.fields
            || m.fields > budget.complexity
            || m.aliases > budget.aliases
            || nest > budget.literal_nesting
        {
            over.push(format!(
                "{name}: depth {} fields {} aliases {} nesting {nest}",
                m.depth, m.fields, m.aliases
            ));
        }
    }
    eprintln!(
        "{} tools; maxima: depth {}, fields {}, aliases {}, literal nesting {}",
        names.len(),
        worst.0,
        worst.1,
        worst.2,
        worst.3
    );
    assert!(
        over.is_empty(),
        "tools over the signed-in budget:\n{}",
        over.join("\n")
    );
}
