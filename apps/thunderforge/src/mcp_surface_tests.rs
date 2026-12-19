//! Spec 107 T041: the schema the product serves, packs included, holds to
//! the assistant surface. The twin of the server's `mcp_surface_tests`,
//! which sees only the server's own fields.
//!
//! Every root query and mutation is tagged `@mcp`, listed in the server's
//! `NOT_EXPOSED`, or listed in its pack's `mcp_not_exposed`: exactly one.
//! No pack field is tagged in version 1.

use std::collections::BTreeMap;

use async_graphql::Schema;
use thunderforge_server::graphql::SubscriptionRoot;
use thunderforge_server::graphql::mcp_surface_tables::{
    ACCOUNT_AND_ADMIN, DELETING, DELETING_PREFIXES, JSON_ARGUMENTS, NOT_EXPOSED, TABLE_RUNNING,
    json_argument_paths,
};
use thunderforge_server::mcp::tools::McpSurface;
use thunderforge_server::mcp::tools::surface::{OperationKind, SchemaIndex};
use thunderforge_server::play_pause::surface::pack_surfaces;

use crate::schema_roots::{AppMutationRoot, AppQueryRoot};

fn merged_sdl() -> String {
    Schema::build(
        AppQueryRoot::default(),
        AppMutationRoot::default(),
        SubscriptionRoot,
    )
    .finish()
    .sdl()
}

#[test]
fn every_merged_root_field_is_a_tool_or_says_why_not_exactly_once() {
    let sdl = merged_sdl();
    let index = SchemaIndex::parse(&sdl).expect("the schema parses");
    let surface = McpSurface::from_sdl(&sdl).expect("the tags make tools");

    // Where each field is accounted for.
    let mut places: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for tool in surface.tools() {
        places
            .entry(tool.name.clone())
            .or_default()
            .push("@mcp".into());
    }
    for (field, _) in NOT_EXPOSED {
        places
            .entry((*field).into())
            .or_default()
            .push("NOT_EXPOSED".into());
    }
    let mut pack_fields = Vec::new();
    for pack in pack_surfaces() {
        for (field, reason) in pack.mcp_not_exposed {
            assert!(!reason.trim().is_empty(), "{field} has no reason");
            pack_fields.push(*field);
            places
                .entry((*field).into())
                .or_default()
                .push(format!("{}'s mcp_not_exposed", pack.system_id));
        }
    }

    let mut wrong = Vec::new();
    for op in [OperationKind::Query, OperationKind::Mutation] {
        let root = index.root(op).expect("the root");
        for field in index.fields(root) {
            let name = field.node.name.node.to_string();
            match places.get(&name).map(Vec::len) {
                None => wrong.push(format!("{name}: unclassified")),
                Some(1) => {}
                Some(_) => wrong.push(format!("{name}: in {:?}", places[&name])),
            }
        }
    }
    for tool in surface.tools() {
        let name = tool.name.as_str();
        if pack_fields.contains(&name) {
            wrong.push(format!("{name}: a pack field tagged in version 1"));
        }
        // A removal of content an assistant writes is a tool under its own
        // scope, `content:delete`, which only the person can grant.
        let deleting = tool.scope != thunderforge_server::mcp::scopes::CONTENT_DELETE
            && (DELETING.contains(&name) || DELETING_PREFIXES.iter().any(|p| name.starts_with(p)));
        if TABLE_RUNNING.contains(&name) || deleting || ACCOUNT_AND_ADMIN.contains(&name) {
            wrong.push(format!("{name}: deny-listed but tagged"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Spec 121 (G6), the merged twin: a pack's tool taking `JSON` is listed in
/// `JSON_ARGUMENTS` with why it carries no reaching id, as the service's
/// own are.
#[test]
fn every_merged_json_argument_is_listed_with_a_reason() {
    let sdl = merged_sdl();
    let index = SchemaIndex::parse(&sdl).expect("the schema parses");
    let surface = McpSurface::from_sdl(&sdl).expect("the tags make tools");
    let unlisted: Vec<(String, String)> = surface
        .tools()
        .iter()
        .flat_map(|t| {
            json_argument_paths(&index, t)
                .into_iter()
                .map(|p| (t.name.clone(), p))
        })
        .filter(|(tool, path)| {
            !JSON_ARGUMENTS
                .iter()
                .any(|(t, p, _)| t == tool && p == path)
        })
        .collect();
    assert!(
        unlisted.is_empty(),
        "JSON arguments not in JSON_ARGUMENTS: {unlisted:?}"
    );
}
