//! What the generator reads (FR-007, FR-012; research R5): `mbr-storyboard`
//! writes the words, this puts our rows in its terms.
//!
//! A generator has never heard a character's name, so the short description
//! stands in for it, tied to the picture it is in: "the tall woman in dented
//! silver plate from image 1".

use mbr_storyboard::{Character, Error, Library, Place, Scene, Shot, View};
use uuid::Uuid;

/// A character in a picture: its sheet's version, and how it is described.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cast {
    pub version_id: Uuid,
    pub name: String,
    pub subject: String,
}

/// Where a picture happens: a view's version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backdrop {
    pub version_id: Uuid,
    pub place: String,
    pub view: String,
}

/// The words, and the versions they call "image 1", "image 2" and so on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Painted {
    pub prompt: String,
    pub order: Vec<Uuid>,
}

/// "A tall woman in dented silver plate." as the library wants it: no
/// article, no closing stop.
fn kind(subject: &str) -> String {
    let subject = subject.trim().trim_end_matches('.').trim_end();
    let bare = subject
        .split_once(char::is_whitespace)
        .and_then(|(first, rest)| {
            ["a", "an", "the", "one"]
                .iter()
                .any(|article| first.eq_ignore_ascii_case(article))
                .then(|| rest.trim_start())
        });
    bare.unwrap_or(subject).to_owned()
}

fn character(cast: &Cast) -> Character {
    let key = cast.version_id.to_string();
    Character {
        name: cast.name.clone(),
        kind: kind(&cast.subject),
        sheet: Some(key.clone()),
        key,
        ..Character::default()
    }
}

/// A picture of these characters, in this place: they come first, in the
/// order given, and the place last.
pub fn painting(words: &str, cast: &[Cast], at: Option<&Backdrop>) -> Result<Painted, Error> {
    let place = at.map(|at| {
        let key = at.version_id.to_string();
        Place {
            key: key.clone(),
            name: at.place.clone(),
            views: vec![View {
                key: key.clone(),
                name: at.view.clone(),
                picture: Some(key),
                ..View::default()
            }],
            ..Place::default()
        }
    });
    let scene = Scene {
        place: place.as_ref().map(|p| p.key.clone()),
        ..Scene::default()
    };
    let shot = Shot {
        picture: words.to_owned(),
        cast: cast.iter().map(|c| c.version_id.to_string()).collect(),
        view: scene.place.clone(),
        ..Shot::default()
    };
    let library = Library {
        characters: cast.iter().map(character).collect(),
        places: place.into_iter().collect(),
    };
    let painting = library.painting("", &scene, &shot)?;
    Ok(Painted {
        prompt: painting.prompt,
        // Every key above is a version's id.
        order: painting
            .references
            .iter()
            .filter_map(|key| key.parse().ok())
            .collect(),
    })
}

/// A character's reference sheet; from its portrait, that is image 1. The
/// words, what it wears and how it stands, may be empty.
pub fn sheet(subject: &str, words: &str, from_portrait: bool) -> String {
    Character {
        kind: kind(subject),
        looks: words.to_owned(),
        ..Character::default()
    }
    .sheet_prompt("", from_portrait)
}

/// One view of a place, on its own (FR-014).
pub fn view(words: &str) -> String {
    let view = View {
        words: words.to_owned(),
        ..View::default()
    };
    Place::default().view_prompt(&view, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cast(name: &str, subject: &str) -> Cast {
        Cast {
            version_id: Uuid::now_v7(),
            name: name.into(),
            subject: subject.into(),
        }
    }

    fn hall() -> Backdrop {
        Backdrop {
            version_id: Uuid::now_v7(),
            place: "The Gilded Hall".into(),
            view: "the hearth".into(),
        }
    }

    #[test]
    fn a_name_becomes_what_the_character_is_and_its_picture() {
        let maren = cast("Maren", "A tall woman in dented silver plate.");
        let got = painting(
            "Maren waits by the door",
            std::slice::from_ref(&maren),
            None,
        )
        .unwrap();
        assert!(
            got.prompt.starts_with(
                "The tall woman in dented silver plate from image 1 waits by the door."
            ),
            "{}",
            got.prompt
        );
        assert!(!got.prompt.contains("Maren"), "{}", got.prompt);
        assert_eq!(got.order, [maren.version_id]);
    }

    #[test]
    fn characters_come_in_the_order_asked_and_the_place_last() {
        let (a, b, c) = (
            cast("Maren", "a tall woman"),
            cast("Issarel", "an elf in green"),
            cast("Dob", "the stout dwarf"),
        );
        let at = hall();
        let got = painting(
            "Dob argues with Maren while Issarel listens",
            &[a.clone(), b.clone(), c.clone()],
            Some(&at),
        )
        .unwrap();
        assert_eq!(
            got.order,
            [a.version_id, b.version_id, c.version_id, at.version_id]
        );
        for part in [
            "The stout dwarf from image 3 argues",
            "the tall woman from image 1",
            "the elf in green from image 2",
            "the place from image 4",
        ] {
            assert!(got.prompt.contains(part), "{part}: {}", got.prompt);
        }
    }

    #[test]
    fn someone_the_words_do_not_name_is_still_tied_to_a_picture() {
        let maren = cast("Maren", "a tall woman");
        let got = painting("A duel at dawn", std::slice::from_ref(&maren), None).unwrap();
        assert!(
            got.prompt
                .contains("The tall woman is the one from image 1."),
            "{}",
            got.prompt
        );
    }

    #[test]
    fn a_place_alone_is_image_1() {
        let at = hall();
        let got = painting("An empty table", &[], Some(&at)).unwrap();
        assert_eq!(got.order, [at.version_id]);
        assert!(
            got.prompt.contains("the place from image 1"),
            "{}",
            got.prompt
        );
    }

    #[test]
    fn a_fourth_character_is_refused() {
        let four: Vec<Cast> = (0..4).map(|n| cast(&format!("N{n}"), "a guard")).collect();
        assert!(matches!(
            painting("Four guards", &four, None),
            Err(Error::Crowded(4))
        ));
    }

    #[test]
    fn a_sheet_says_who_and_whether_it_starts_from_the_portrait() {
        let plain = sheet("a tall woman", "Dented silver plate, a scar", false);
        assert!(plain.contains("of one tall woman:"), "{plain}");
        assert!(plain.contains("Dented silver plate, a scar."), "{plain}");
        assert!(!plain.contains("image 1"), "{plain}");
        let from = sheet("a tall woman", "Dented silver plate", true);
        assert!(from.contains("of the tall woman from image 1:"), "{from}");
    }

    #[test]
    fn a_sheet_without_clothes_or_pose_still_reads_well() {
        for (from_portrait, who) in [
            (false, "of one woman, a tall red head:"),
            (true, "of the woman, a tall red head from image 1:"),
        ] {
            let words = sheet("woman, a tall red head", "", from_portrait);
            assert!(words.contains(who), "{words}");
            for hole in ["  ", ". .", "..", " .", ",."] {
                assert!(!words.contains(hole), "{hole:?}: {words}");
            }
        }
    }

    #[test]
    fn a_view_is_its_own_words_with_nobody_there() {
        let words = view("The hearth, two chairs");
        assert!(
            words.starts_with("The hearth, two chairs. Nobody is there."),
            "{words}"
        );
        assert!(!words.contains("image 1"), "{words}");
    }

    #[test]
    fn only_a_leading_article_is_dropped() {
        assert_eq!(kind("An elf"), "elf");
        assert_eq!(kind(" the One-Eyed King. "), "One-Eyed King");
        assert_eq!(kind("anvil-armed smith"), "anvil-armed smith");
        assert_eq!(kind("a"), "a");
    }
}
