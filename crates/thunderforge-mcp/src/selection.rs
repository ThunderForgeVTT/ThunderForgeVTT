//! The default selection set of a tool's return type (research R3).
//!
//! Every scalar and enum field of the type, and of each object field one
//! level down. Fields that need arguments are skipped, and a list selects
//! the same as its item. Paged results therefore come back as their page
//! (`{ nodes { .. } nextCursor }`), never expanded further.

use async_graphql::parser::types::{FieldDefinition, TypeKind};

use crate::surface::{SchemaIndex, base_name};

/// The selection for a field returning `type_text` (`[LoreEntry!]!`), or
/// `None` when the type is a scalar or an enum and takes none.
#[must_use]
pub fn default_selection(index: &SchemaIndex, type_text: &str) -> Option<String> {
    let name =
        type_text.trim_matches(|c: char| c == '[' || c == ']' || c == '!' || c.is_whitespace());
    let kind = &index.get(name)?.kind;
    let parts: Vec<String> = match kind {
        TypeKind::Object(_) | TypeKind::Interface(_) => {
            let mut parts: Vec<String> = index
                .fields(name)
                .iter()
                .map(|f| &f.node)
                .filter(|f| !needs_arguments(f))
                .filter_map(|f| {
                    let field = f.name.node.as_str();
                    let ty = base_name(&f.ty.node);
                    if is_leaf(index, ty) {
                        Some(field.to_owned())
                    } else {
                        leaves(index, ty).map(|inner| format!("{field} {inner}"))
                    }
                })
                .collect();
            if parts.is_empty() {
                parts.push("__typename".into());
            }
            parts
        }
        TypeKind::Union(union) => std::iter::once("__typename".to_owned())
            .chain(union.members.iter().filter_map(|member| {
                let member = member.node.as_str();
                leaves(index, member).map(|inner| format!("... on {member} {inner}"))
            }))
            .collect(),
        _ => return None,
    };
    Some(format!("{{ {} }}", parts.join(" ")))
}

/// `{ a b c }`: the scalar and enum fields of an object or interface type
/// that need no arguments, or `None` if there are none.
fn leaves(index: &SchemaIndex, type_name: &str) -> Option<String> {
    let names: Vec<&str> = index
        .fields(type_name)
        .iter()
        .map(|f| &f.node)
        .filter(|f| !needs_arguments(f) && is_leaf(index, base_name(&f.ty.node)))
        .map(|f| f.name.node.as_str())
        .collect();
    (!names.is_empty()).then(|| format!("{{ {} }}", names.join(" ")))
}

/// A scalar or an enum: built in, declared, or unknown to the index (which
/// can only be a built-in scalar).
fn is_leaf(index: &SchemaIndex, type_name: &str) -> bool {
    match index.get(type_name).map(|t| &t.kind) {
        None | Some(TypeKind::Scalar | TypeKind::Enum(_)) => true,
        Some(_) => false,
    }
}

fn needs_arguments(field: &FieldDefinition) -> bool {
    field
        .arguments
        .iter()
        .any(|a| !a.node.ty.node.nullable && a.node.default_value.is_none())
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
