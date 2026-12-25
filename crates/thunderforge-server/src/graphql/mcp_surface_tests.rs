//! Spec 107 US6: every root field is a tool or says why not, and nothing
//! that runs the table, deletes, or administers is ever a tool.
//!
//! The third use of the closed-list pattern (`admin_surface_tests`,
//! `play_pause_surface_tests`): the fields are read from the server's own
//! schema, so a field added without a decision fails here, naming it.

use std::collections::{BTreeMap, BTreeSet};

use async_graphql::parser::types::{FieldDefinition, TypeKind};
use thunderforge_mcp::McpSurface;
use thunderforge_mcp::surface::{OperationKind, SchemaIndex};

use super::admin_surface_tests::ADMIN_ONLY;
use crate::graphql::mcp_surface_tables::*;
use crate::mcp::mount::DISCARDING;
use crate::mcp::reach::{BARE_ID, NOT_REACHING, confined, tool_kind_of};
use crate::mcp::scopes::{CONTENT_DELETE, SCOPES, is_write};

fn sdl() -> String {
    async_graphql::Schema::build(
        crate::graphql::QueryRoot::default(),
        crate::graphql::MutationRoot::default(),
        crate::graphql::SubscriptionRoot,
    )
    .finish()
    .sdl()
}

/// Every root query and mutation, by name, with whether it is tagged.
fn roots(index: &SchemaIndex) -> BTreeMap<String, (OperationKind, FieldDefinition)> {
    let mut out = BTreeMap::new();
    for op in [OperationKind::Query, OperationKind::Mutation] {
        let root = index.root(op).expect("the root");
        for field in index.fields(root) {
            out.insert(field.node.name.node.to_string(), (op, field.node.clone()));
        }
    }
    out
}

fn is_deleting(name: &str) -> bool {
    DELETING.contains(&name) || DELETING_PREFIXES.iter().any(|p| name.starts_with(p))
}

fn is_account_or_admin(name: &str) -> bool {
    ACCOUNT_AND_ADMIN.contains(&name) || ADMIN_ONLY.iter().any(|(n, _)| *n == name)
}

#[test]
fn every_root_field_is_a_tool_or_says_why_not_exactly_once() {
    let sdl = sdl();
    let index = SchemaIndex::parse(&sdl).expect("the schema parses");
    let surface = McpSurface::from_sdl(&sdl).expect("the tags make tools");
    let tagged: BTreeSet<&str> = surface.tools().iter().map(|t| t.name.as_str()).collect();
    let listed: BTreeMap<&str, usize> =
        NOT_EXPOSED.iter().fold(BTreeMap::new(), |mut m, (n, _)| {
            *m.entry(*n).or_default() += 1;
            m
        });

    let mut unclassified = Vec::new();
    let mut both = Vec::new();
    for name in roots(&index).keys() {
        match (
            tagged.contains(name.as_str()),
            listed.contains_key(name.as_str()),
        ) {
            (false, false) => unclassified.push(name.clone()),
            (true, true) => both.push(name.clone()),
            _ => {}
        }
    }
    let twice: Vec<_> = listed
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(f, _)| *f)
        .collect();
    let roots = roots(&index);
    let stale: Vec<_> = listed.keys().filter(|f| !roots.contains_key(**f)).collect();
    let empty: Vec<_> = NOT_EXPOSED
        .iter()
        .filter(|(_, r)| r.trim().is_empty())
        .map(|(f, _)| *f)
        .collect();
    assert!(
        unclassified.is_empty()
            && both.is_empty()
            && twice.is_empty()
            && stale.is_empty()
            && empty.is_empty(),
        "unclassified (tag it @mcp or add it to NOT_EXPOSED with a reason): {unclassified:#?}\n\
         tagged and also listed: {both:?}\nlisted twice: {twice:?}\n\
         listed but not in the schema: {stale:?}\nlisted without a reason: {empty:?}"
    );
}

#[test]
fn no_tag_sits_on_the_table_on_a_deletion_or_on_administration() {
    let surface = McpSurface::from_sdl(&sdl()).expect("the tags make tools");
    let mut wrong = Vec::new();
    for tool in surface.tools() {
        let name = tool.name.as_str();
        if TABLE_RUNNING.contains(&name) {
            wrong.push(format!("{name}: runs the table"));
        }
        // Removal is a tool only under `content:delete`, and that scope
        // only removes. `NOT_A_REMOVAL` names the edits that only sound so.
        let removes = !NOT_A_REMOVAL.iter().any(|(n, _)| *n == name)
            && (is_deleting(name) || name.starts_with("detach") || name.starts_with("clear"));
        match (tool.scope == CONTENT_DELETE, removes) {
            (false, true) => wrong.push(format!("{name}: deletes outside `content:delete`")),
            (true, false) => {
                wrong.push(format!("{name}: under `content:delete` but not a removal"))
            }
            _ => {}
        }
        if is_account_or_admin(name) {
            wrong.push(format!("{name}: administers an account or the instance"));
        }
    }
    for (name, reason) in NOT_A_REMOVAL {
        assert!(!reason.trim().is_empty(), "{name} has no reason");
        if surface.tool(name).is_none() {
            wrong.push(format!("{name}: NOT_A_REMOVAL names no tool"));
        }
    }
    // The mark is set and cleared under one scope (spec 126's contract).
    for name in ["setRulesMark", "clearRulesMark"] {
        assert_eq!(
            surface.tool(name).expect("a tool").scope,
            "items:write",
            "{name}"
        );
    }
    assert!(wrong.is_empty(), "never a tool: {wrong:#?}");
}

#[test]
fn the_deny_lists_name_real_fields() {
    let index = SchemaIndex::parse(&sdl()).expect("the schema parses");
    let roots = roots(&index);
    let stale: Vec<_> = TABLE_RUNNING
        .iter()
        .chain(DELETING)
        .chain(ACCOUNT_AND_ADMIN)
        .filter(|f| !roots.contains_key(**f))
        .collect();
    assert!(
        stale.is_empty(),
        "deny-listed but not in the schema: {stale:?}"
    );
}

#[test]
fn every_scope_used_is_declared() {
    let surface = McpSurface::from_sdl(&sdl()).expect("the tags make tools");
    let unknown: Vec<_> = surface
        .tools()
        .iter()
        .filter(|t| !SCOPES.iter().any(|(s, _)| *s == t.scope))
        .map(|t| format!("{}: {}", t.name, t.scope))
        .collect();
    assert!(unknown.is_empty(), "scopes not in SCOPES: {unknown:?}");
}

/// The id names under an argument (UUID-typed or id-looking), input
/// objects included.
fn uuid_names(
    index: &SchemaIndex,
    name: &str,
    ty: &str,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) {
    // Reach reads any id-looking name, whatever its type, so each must be
    // one it knows (a UUID it maps, or a name in `NOT_REACHING`).
    if ty == "UUID" || crate::mcp::reach::looks_like_id(name) {
        out.push(name.to_owned());
        return;
    }
    if !seen.insert(ty.to_owned()) {
        return;
    }
    if let Some(def) = index.get(ty)
        && let TypeKind::InputObject(input) = &def.kind
    {
        for field in &input.fields {
            let field = &field.node;
            let base = base(&field.ty.node.to_string());
            uuid_names(index, field.name.node.as_str(), &base, seen, out);
        }
    }
}

fn base(ty: &str) -> String {
    ty.trim_matches(|c| c == '[' || c == ']' || c == '!')
        .to_owned()
}

#[test]
fn tagged_arguments_are_ones_reach_can_check() {
    let sdl = sdl();
    let index = SchemaIndex::parse(&sdl).expect("the schema parses");
    let surface = McpSurface::from_sdl(&sdl).expect("the tags make tools");
    let mut wrong = Vec::new();
    for tool in surface.tools() {
        let mut ids = Vec::new();
        for arg in &tool.arguments {
            if arg.base_type == "Upload" {
                wrong.push(format!("{}: `{}` is an upload", tool.name, arg.name));
            }
            uuid_names(
                &index,
                &arg.name,
                &arg.base_type,
                &mut BTreeSet::new(),
                &mut ids,
            );
        }
        for id in ids {
            let bare = id == "id" && BARE_ID.iter().any(|(t, _)| *t == tool.name);
            if !bare
                && !NOT_REACHING.contains(&id.as_str())
                && !confined(&tool.name, &id)
                && tool_kind_of(&tool.name, &id).is_none()
            {
                wrong.push(format!("{}: reach does not know `{id}`", tool.name));
            }
        }
        if tool.operation == OperationKind::Mutation
            && is_write(&tool.scope)
            && tool.scope != CONTENT_DELETE
            && tool.writes.is_none()
            && !WRITES_UNTAGGED.iter().any(|(name, _)| *name == tool.name)
        {
            let has_id = match index.get(&base(&tool.return_type)).map(|d| &d.kind) {
                Some(TypeKind::Object(o)) => o.fields.iter().any(|f| f.node.name.node == "id"),
                _ => false,
            };
            if !has_id {
                wrong.push(format!(
                    "{}: says neither what it writes nor returns an id",
                    tool.name
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The words of a tool's default selection.
fn selected(surface: &McpSurface, tool: &str) -> BTreeSet<String> {
    let selection = surface
        .tool(tool)
        .unwrap_or_else(|| panic!("{tool} is a tool"))
        .selection
        .clone()
        .unwrap_or_default();
    selection
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Spec 117 (FR-042, FR-043, T037): a lore write and a nested entry answer
/// without the text; a root read keeps it.
#[test]
fn lore_bodies_are_answered_only_by_root_reads() {
    let surface = McpSurface::from_sdl(&sdl()).unwrap();
    for write in [
        "createLoreEntry",
        "updateLoreEntry",
        "moveLoreEntry",
        "importLorePage",
    ] {
        let words = selected(&surface, write);
        assert!(
            !words.contains("content") && !words.contains("renderedHtml"),
            "{write} answers a body: {words:?}"
        );
    }
    for nested in ["loreEntryRelationships", "loreUnlinkedMentions"] {
        let words = selected(&surface, nested);
        assert!(!words.contains("renderedHtml"), "{nested}: {words:?}");
    }
    assert!(selected(&surface, "loreEntry").contains("content"));
    assert!(selected(&surface, "loreEntryById").contains("content"));
    let edit = selected(&surface, "editLoreEntry");
    assert!(
        edit.contains("diff") && !edit.contains("content"),
        "{edit:?}"
    );
}

/// Spec 119 pilot follow-up (T085): the plan tool answers each content
/// row's `link`, so an assistant can show quantities, uses and choices
/// before it accepts.
#[test]
fn the_dnd_beyond_plan_answers_each_content_row_s_link() {
    let surface = McpSurface::from_sdl(&sdl()).unwrap();
    let selection = surface
        .tool("dndBeyondImportPlan")
        .and_then(|t| t.selection.clone())
        .expect("dndBeyondImportPlan selects");
    assert!(
        selection
            // Spec 122: the character's own text and numbers ride on the link.
            .contains(
                "link { prepared uses recharge quantity attuned equipped choice grantedBy details attack }"
            ),
        "{selection}"
    );
    assert!(selection.contains("content {"), "{selection}");
}

/// T085: `@mcpExpand` is opt-in. With it stripped from the SDL, every tool
/// but the ones answering a `SheetContentChange` one level down selects
/// byte for byte what it selects with it.
#[test]
fn mcp_expand_changes_no_other_tool_s_selection() {
    let with = McpSurface::from_sdl(&sdl()).unwrap();
    let stripped: String = sdl()
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("directive ") {
                line.to_owned()
            } else {
                line.replace(" @mcpExpand", "")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let without = McpSurface::from_sdl(&stripped).unwrap();
    assert_eq!(with.tools().len(), without.tools().len());
    let changed: BTreeSet<String> = with
        .tools()
        .iter()
        .filter(|tool| {
            let other = without.tool(&tool.name).expect("same tools");
            other.selection != tool.selection
        })
        .map(|tool| tool.name.clone())
        .collect();
    assert_eq!(
        changed,
        BTreeSet::from(["dndBeyondImportPlan".to_owned()]),
        "only the plan tool selects differently"
    );
}

/// Spec 121 (G1): a client asks the person before a destructive tool. Every
/// removal (`content:delete`) and every write that throws something away
/// (`DISCARDING`) says it is destructive; no other write does, and every
/// read is read-only.
#[test]
fn every_removal_is_destructive_and_nothing_else_is() {
    let surface = crate::mcp::mount::surface_from_sdl(&sdl()).expect("the tags make tools");
    let mut wrong = Vec::new();
    for (name, reason) in DISCARDING {
        assert!(!reason.trim().is_empty(), "{name} has no reason");
        match surface.tool(name) {
            Some(t) if t.operation == OperationKind::Mutation && t.scope != CONTENT_DELETE => {}
            _ => wrong.push(format!(
                "{name}: DISCARDING names no write outside content:delete"
            )),
        }
    }
    for tool in surface.tools() {
        let hints = tool.annotations();
        let should = tool.operation == OperationKind::Mutation
            && (tool.scope == CONTENT_DELETE || DISCARDING.iter().any(|(n, _)| *n == tool.name));
        match tool.operation {
            OperationKind::Query => {
                if hints.read_only_hint != Some(true) || hints.destructive_hint == Some(true) {
                    wrong.push(format!("{}: a read not hinted read-only", tool.name));
                }
            }
            OperationKind::Mutation => {
                if hints.destructive_hint != Some(should) {
                    wrong.push(format!(
                        "{}: destructive hint {:?}, should be {should}",
                        tool.name, hints.destructive_hint
                    ));
                }
            }
        }
    }
    assert!(
        surface.tools().iter().any(|t| t.scope == CONTENT_DELETE),
        "no removal to check"
    );
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Spec 121 (G6): reach sees ids inside a `JSON` argument only by their
/// key's name, so every `JSON` a tool takes is listed with why it carries
/// no id that reaches a world; one added without a reason fails here.
#[test]
fn every_json_argument_is_listed_with_a_reason() {
    let sdl = sdl();
    let index = SchemaIndex::parse(&sdl).expect("the schema parses");
    let surface = McpSurface::from_sdl(&sdl).expect("the tags make tools");
    let found: BTreeSet<(String, String)> = surface
        .tools()
        .iter()
        .flat_map(|t| {
            json_argument_paths(&index, t)
                .into_iter()
                .map(|p| (t.name.clone(), p))
        })
        .collect();
    let listed: BTreeSet<(String, String)> = JSON_ARGUMENTS
        .iter()
        .map(|(t, p, reason)| {
            assert!(!reason.trim().is_empty(), "{t}.{p} has no reason");
            ((*t).to_owned(), (*p).to_owned())
        })
        .collect();
    let unlisted: Vec<_> = found.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&found).collect();
    assert!(
        unlisted.is_empty(),
        "JSON arguments not in JSON_ARGUMENTS: {unlisted:?}"
    );
    assert!(
        stale.is_empty(),
        "JSON_ARGUMENTS names no such argument: {stale:?}"
    );
}
