//! T017: the default selection set of a return type.

use super::*;
use crate::surface::SchemaIndex;
use crate::test_fixture::{FIXTURE_SDL, fixture_with};

fn select(sdl: &str, ty: &str) -> Option<String> {
    let index = SchemaIndex::parse(sdl).expect("sdl parses");
    default_selection(&index, ty)
}

#[test]
fn scalars_enums_and_one_level_of_objects() {
    // `links` and `summary` need arguments and are skipped; `revisions` only
    // has optional ones and is kept; `world.owner` is two levels down; and
    // `tagless` has nothing selectable one level down, so it goes too.
    assert_eq!(
        select(FIXTURE_SDL, "LoreEntry").as_deref(),
        Some(
            "{ id title kind tags world { id name } author { id displayName } \
             revisions { id body } }"
        )
    );
}

#[test]
fn a_list_selects_the_same_as_its_item() {
    let one = select(FIXTURE_SDL, "LoreEntry");
    assert_eq!(select(FIXTURE_SDL, "[LoreEntry!]!"), one);
    assert_eq!(select(FIXTURE_SDL, "LoreEntry!"), one);
    assert_eq!(select(FIXTURE_SDL, "[LoreEntry]"), one);
}

#[test]
fn a_page_selects_its_nodes_scalars_and_cursor() {
    assert_eq!(
        select(FIXTURE_SDL, "LoreEntryPage!").as_deref(),
        Some("{ nodes { id title kind tags } nextCursor }")
    );
}

#[test]
fn scalars_and_enums_need_no_selection() {
    assert_eq!(select(FIXTURE_SDL, "Int!"), None);
    assert_eq!(select(FIXTURE_SDL, "[String!]!"), None);
    assert_eq!(select(FIXTURE_SDL, "LoreKind"), None);
    assert_eq!(select(FIXTURE_SDL, "UUID"), None);
}

#[test]
fn an_object_with_nothing_selectable_falls_back_to_typename() {
    let sdl = fixture_with("", "") + "\ntype Empty { inner(arg: Int!): Int }\n";
    assert_eq!(select(&sdl, "Empty").as_deref(), Some("{ __typename }"));
}

#[test]
fn a_union_selects_typename_and_each_members_scalars() {
    let sdl = fixture_with("", "") + "\nunion Found = User | World\n";
    assert_eq!(
        select(&sdl, "Found").as_deref(),
        Some("{ __typename ... on User { id displayName } ... on World { id name } }")
    );
}

#[test]
fn an_interface_selects_like_an_object() {
    let sdl = fixture_with("", "") + "\ninterface Named { id: UUID! name: String! owner: User! }\n";
    assert_eq!(
        select(&sdl, "Named").as_deref(),
        Some("{ id name owner { id displayName } }")
    );
}

/// Spec 117 (research R1): a body is selected only on the type a read
/// tool returns, never one level down and never in a write's answer.
const BODIES: &str = r#"
directive @mcpBody on FIELD_DEFINITION
scalar UUID
type Entry {
  id: UUID!
  title: String!
  content: String! @mcpBody
  renderedHtml: String! @mcpBody
  other: Entry
}
type Hit {
  excerpt: String!
  entry: Entry!
}
type Page {
  nodes: [Entry!]!
  nextCursor: String
}
"#;

fn select_for(ty: &str, operation: OperationKind) -> Option<String> {
    let index = SchemaIndex::parse(BODIES).expect("sdl parses");
    default_selection_for(&index, ty, operation)
}

#[test]
fn a_read_keeps_the_bodies_of_what_it_returns() {
    let full = Some("{ id title content renderedHtml other { id title } }".to_owned());
    assert_eq!(select_for("Entry", OperationKind::Query), full);
    assert_eq!(select_for("[Entry!]!", OperationKind::Query), full);
}

#[test]
fn a_body_one_level_down_is_left_out() {
    assert_eq!(
        select_for("Hit", OperationKind::Query).as_deref(),
        Some("{ excerpt entry { id title } }")
    );
    assert_eq!(
        select_for("Page", OperationKind::Query).as_deref(),
        Some("{ nodes { id title } nextCursor }")
    );
}

#[test]
fn a_write_answers_without_bodies() {
    assert_eq!(
        select_for("Entry!", OperationKind::Mutation).as_deref(),
        Some("{ id title other { id title } }")
    );
    assert_eq!(
        select_for("Hit", OperationKind::Mutation).as_deref(),
        Some("{ excerpt entry { id title } }")
    );
}

#[test]
fn the_plain_selection_is_a_reads() {
    let index = SchemaIndex::parse(BODIES).expect("sdl parses");
    assert_eq!(
        default_selection(&index, "Entry"),
        select_for("Entry", OperationKind::Query)
    );
}

/// Spec 119 pilot follow-up (T085): an `@mcpExpand` field one level down is
/// selected with its own leaves, and only its leaves.
const EXPANDS: &str = r#"
directive @mcpExpand on FIELD_DEFINITION
type Plan {
  hash: String!
  content: [Change!]!
  plain: [Plain!]!
}
type Change {
  kind: String!
  link: Link! @mcpExpand
  other: Link!
}
type Plain {
  kind: String!
  link: Link!
}
type Link {
  quantity: Int
  choice: String
  grantedBy: [String!]!
  deeper: Deeper @mcpExpand
}
type Deeper {
  x: Int
}
"#;

#[test]
fn an_expanded_field_one_level_down_brings_its_leaves() {
    assert_eq!(
        select(EXPANDS, "Plan").as_deref(),
        Some(
            "{ hash content { kind link { quantity choice grantedBy } } \
             plain { kind } }"
        )
    );
}

#[test]
fn an_expanded_field_is_judged_where_it_sits() {
    // On the type a tool returns, every object field already brings its
    // leaves, marked or not. One level down from there (`Link`), the marked
    // `deeper` is the field the rule expands, with its leaves and no more.
    assert_eq!(
        select(EXPANDS, "Change").as_deref(),
        Some(
            "{ kind link { quantity choice grantedBy deeper { x } } \
             other { quantity choice grantedBy deeper { x } } }"
        )
    );
    // Reached through an expansion, `deeper` is not expanded again.
    assert!(!select(EXPANDS, "Plan").unwrap().contains("deeper"));
}

#[test]
fn without_the_directive_the_selection_is_unchanged() {
    let stripped = EXPANDS.replace(": Link! @mcpExpand", ": Link!");
    assert_eq!(
        select(&stripped, "Plan").as_deref(),
        Some("{ hash content { kind } plain { kind } }")
    );
    // The directive only adds the expanded field: drop it from the expanded
    // selection and the rest is byte-identical.
    let expanded = select(EXPANDS, "Plan").unwrap();
    assert_eq!(
        expanded.replace(" link { quantity choice grantedBy }", ""),
        select(&stripped, "Plan").unwrap()
    );
}
