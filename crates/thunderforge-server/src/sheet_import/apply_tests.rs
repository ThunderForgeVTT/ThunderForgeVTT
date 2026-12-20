//! Spec 048 T045/T046: what has no field lands in the notes, under its
//! heading, and a re-import replaces that block instead of stacking another.

use super::{NOTES_HEADING, notes_with_unmapped};

fn lines(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(label, value)| (label.to_string(), value.to_string()))
        .collect()
}

#[test]
fn unmapped_values_go_under_the_heading_after_what_the_player_wrote() {
    let notes = notes_with_unmapped(
        Some("Owes the guild 40 gp."),
        &lines(&[("Defenses", "Disease - Immunity")]),
    );
    assert_eq!(
        notes,
        format!("Owes the guild 40 gp.\n\n{NOTES_HEADING}\n- Defenses: Disease - Immunity")
    );
}

#[test]
fn a_reimport_replaces_the_block_and_keeps_the_players_words() {
    let first = notes_with_unmapped(Some("Mine."), &lines(&[("Defenses", "Disease - Immunity")]));
    let again = notes_with_unmapped(Some(&first), &lines(&[("Encumbrance", "Light")]));
    assert_eq!(
        again,
        format!("Mine.\n\n{NOTES_HEADING}\n- Encumbrance: Light")
    );
    assert_eq!(again.matches(NOTES_HEADING).count(), 1);
}

#[test]
fn nothing_unmapped_leaves_no_heading() {
    assert_eq!(notes_with_unmapped(None, &[]), "");
    assert_eq!(notes_with_unmapped(Some("Mine.\n"), &[]), "Mine.");
}

// Spec 119 T092: a removal never takes a link the same apply writes, and a
// link read back under another name is the one written over.

mod links {
    use std::collections::BTreeSet;

    use serde_json::Value;
    use thunderforge_sheet_import::{
        ContentChange, ContentLink, ContentTarget, PlanCertainty, Resolution,
    };
    use uuid::Uuid;

    use super::super::{LinkTarget, existing_link, unlink_target};

    fn change(name: &str, resolution: Resolution, removed: bool) -> ContentChange {
        ContentChange {
            kind: "feature".into(),
            name: name.into(),
            normalised: name.to_lowercase(),
            target: ContentTarget::Ability {
                vocabulary: "feature".into(),
            },
            resolution,
            fields: Value::Null,
            content_hash: String::new(),
            link: ContentLink::default(),
            certainty: PlanCertainty::Read,
            reason: None,
            source: None,
            removed,
            linked: removed,
            from: Vec::new(),
            identity: None,
        }
    }

    #[test]
    fn a_removal_skips_a_piece_the_plan_links() {
        let piece = Uuid::new_v4();
        let leaving = change(
            "unarmed strike",
            Resolution::StagedExisting {
                id: piece.to_string(),
            },
            true,
        );
        let written = BTreeSet::from([(false, piece)]);
        assert_eq!(unlink_target(&leaving, false, &written).unwrap(), None);
        // The same id in the other table is another link.
        let items = BTreeSet::from([(true, piece)]);
        assert_eq!(unlink_target(&leaving, false, &items).unwrap(), Some(piece));
        assert_eq!(
            unlink_target(&leaving, false, &BTreeSet::new()).unwrap(),
            Some(piece)
        );
    }

    #[test]
    fn the_link_to_the_piece_is_written_over_before_one_of_the_name() {
        let (piece, other) = (Uuid::new_v4(), Uuid::new_v4());
        let (by_piece, by_name) = (Uuid::new_v4(), Uuid::new_v4());
        let links = [
            (by_name, [None, Some(other)], "Hempen Rope", Some("feature")),
            (
                by_piece,
                [Some(piece), None],
                "Rope, hempen (50 feet)",
                Some("feature"),
            ),
        ];
        let rope = change(
            "hempen rope",
            Resolution::World {
                id: piece.to_string(),
            },
            false,
        );
        assert_eq!(
            existing_link(links.iter().copied(), &rope, &LinkTarget::World(piece)),
            Some(by_piece)
        );
        let fresh = Uuid::new_v4();
        assert_eq!(
            existing_link(links.iter().copied(), &rope, &LinkTarget::Staged(fresh)),
            Some(by_name),
            "else by name"
        );
        // A piece staged again because it differs writes over the link to
        // the piece it differs from.
        let differs = change(
            "something else",
            Resolution::Differs {
                id: piece.to_string(),
            },
            false,
        );
        assert_eq!(
            existing_link(links.iter().copied(), &differs, &LinkTarget::Staged(fresh)),
            Some(by_piece)
        );
    }

    /// A feat and a class feature can share a name ("Weapon Mastery"). A
    /// feat with no link to its piece yet must not take over the feature's
    /// link: found re-importing the owner's party, where the feat's choices
    /// landed on the Barbarian feature and the feat kept its old link.
    #[test]
    fn a_link_of_the_name_is_only_taken_when_it_is_of_the_same_kind() {
        let (feature_piece, old_feat, new_feat) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (feature_link, feat_link) = (Uuid::new_v4(), Uuid::new_v4());
        let links = [
            (
                feature_link,
                [Some(feature_piece), None],
                "Weapon Mastery",
                Some("feature"),
            ),
            (
                feat_link,
                [Some(old_feat), None],
                "Weapon Mastery",
                Some("feat"),
            ),
        ];
        let mut feat = change(
            "weapon mastery",
            Resolution::World {
                id: new_feat.to_string(),
            },
            false,
        );
        feat.kind = "feat".into();
        feat.target = ContentTarget::Ability {
            vocabulary: "feat".into(),
        };
        assert_eq!(
            existing_link(links.iter().copied(), &feat, &LinkTarget::World(new_feat)),
            Some(feat_link)
        );
        // A link whose kind is not known still matches by name.
        let unknown = [(feature_link, [None, None], "Weapon Mastery", None)];
        assert_eq!(
            existing_link(unknown.iter().copied(), &feat, &LinkTarget::World(new_feat)),
            Some(feature_link)
        );
    }
}
