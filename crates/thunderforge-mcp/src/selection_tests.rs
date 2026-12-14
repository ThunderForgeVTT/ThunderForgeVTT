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
