//! Spec 113 (research R6): the relationship types every world has.
//!
//! A relationship reads one way from its source ("Hesk is a *member of* the
//! Apprentices") and the other way from its target ("the Apprentices *have
//! member* Hesk"). A both-ways type reads the same from either end. The
//! wording is ThunderForge's own.

/// One built-in relationship type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinRelationshipType {
    /// Stored in `world_lore_relationships.builtin_type`.
    pub key: &'static str,
    /// Read from the source.
    pub forward: &'static str,
    /// Read from the target; `None` when the type reads the same both ways.
    pub reverse: Option<&'static str>,
}

impl BuiltinRelationshipType {
    pub const fn both_ways(&self) -> bool {
        self.reverse.is_none()
    }
}

/// Every built-in type, in the order pickers offer them. "Child of" is
/// `parent_of` read backwards, so the same kinship is never stored twice.
pub const BUILTIN_RELATIONSHIP_TYPES: [BuiltinRelationshipType; 8] = [
    BuiltinRelationshipType {
        key: "member_of",
        forward: "member of",
        reverse: Some("has member"),
    },
    BuiltinRelationshipType {
        key: "ally_of",
        forward: "ally of",
        reverse: None,
    },
    BuiltinRelationshipType {
        key: "enemy_of",
        forward: "enemy of",
        reverse: None,
    },
    BuiltinRelationshipType {
        key: "located_in",
        forward: "located in",
        reverse: Some("location of"),
    },
    BuiltinRelationshipType {
        key: "parent_of",
        forward: "parent of",
        reverse: Some("child of"),
    },
    BuiltinRelationshipType {
        key: "rules",
        forward: "rules",
        reverse: Some("ruled by"),
    },
    BuiltinRelationshipType {
        key: "worships",
        forward: "worships",
        reverse: Some("worshipped by"),
    },
    BuiltinRelationshipType {
        key: "serves",
        forward: "serves",
        reverse: Some("served by"),
    },
];

/// The built-in type stored as `key`.
pub fn builtin_relationship_type(key: &str) -> Option<&'static BuiltinRelationshipType> {
    BUILTIN_RELATIONSHIP_TYPES.iter().find(|t| t.key == key)
}

/// Whether `wording` (case and outer space ignored) is a built-in type's
/// wording in either direction.
pub fn is_builtin_wording(wording: &str) -> bool {
    let wanted = wording.trim().to_lowercase();
    BUILTIN_RELATIONSHIP_TYPES
        .iter()
        .any(|t| t.forward == wanted || t.reverse.is_some_and(|r| r == wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_wordings_are_unique() {
        // Two sets: a key may read the same as its own wording ("serves").
        let mut keys = std::collections::HashSet::new();
        let mut wordings = std::collections::HashSet::new();
        for t in BUILTIN_RELATIONSHIP_TYPES {
            assert!(keys.insert(t.key));
            assert!(wordings.insert(t.forward));
            if let Some(r) = t.reverse {
                assert!(wordings.insert(r));
            }
        }
    }

    #[test]
    fn child_of_is_parent_of_backwards() {
        let parent = builtin_relationship_type("parent_of").unwrap();
        assert_eq!(parent.reverse, Some("child of"));
        assert!(builtin_relationship_type("child_of").is_none());
        assert!(is_builtin_wording(" Child Of "));
        assert!(builtin_relationship_type("ally_of").unwrap().both_ways());
    }
}
