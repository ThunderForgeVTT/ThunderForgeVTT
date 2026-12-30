//! Whether a character is a woman, a man or something else (spec 131).
//!
//! A description such as "a tall red head" leaves a generator to guess, and
//! it guesses again for every picture. The answer leads the description in
//! the words for the sheet and for every later picture, unless the
//! description says it already.

use std::sync::LazyLock;

use async_graphql::{Enum, Error, Result as GraphQLResult};
use serde::Deserialize;

use super::refusal;

/// Most characters of a person's own words for something else.
pub const MAX_DEPICTED_WORDS: usize = 60;

/// The reply when the description and the answer disagree (FR-013).
pub const NOTICE: &str =
    "The short description says otherwise than the answer. The pictures follow the answer.";

/// What a character is, for the words of its pictures.
#[derive(Enum, Copy, Clone, Debug, PartialEq, Eq)]
pub enum DepictedAs {
    Woman,
    Man,
    /// Neither. `depictedWords` may say what, in the person's own words.
    SomethingElse,
}

impl DepictedAs {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Woman => "woman",
            Self::Man => "man",
            Self::SomethingElse => "something_else",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "woman" => Some(Self::Woman),
            "man" => Some(Self::Man),
            "something_else" => Some(Self::SomethingElse),
            _ => None,
        }
    }
}

/// The two fields of a request, as sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asked {
    pub depicted_as: Option<DepictedAs>,
    pub words: Option<String>,
}

/// An answer that may be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Depicted {
    pub depicted_as: DepictedAs,
    /// Only with something else.
    pub words: Option<String>,
}

impl Asked {
    /// The answer, or none when the request says nothing about it.
    pub fn read(&self) -> GraphQLResult<Option<Depicted>> {
        let words = self
            .words
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty());
        if words.is_some() && self.depicted_as != Some(DepictedAs::SomethingElse) {
            return Err(refusal(
                "BAD_INPUT",
                "depictedWords goes with SOMETHING_ELSE only",
            ));
        }
        if words.is_some_and(|w| w.chars().count() > MAX_DEPICTED_WORDS) {
            return Err(refusal(
                "BAD_INPUT",
                format!("Your own words can't be longer than {MAX_DEPICTED_WORDS} characters"),
            ));
        }
        Ok(self.depicted_as.map(|depicted_as| Depicted {
            depicted_as,
            words: words.map(str::to_owned),
        }))
    }

    /// The answer a new sheet needs (FR-002).
    pub fn required(&self) -> GraphQLResult<Depicted> {
        self.read()?.ok_or_else(unanswered)
    }
}

/// No sheet is drawn or uploaded on a guess, an assistant's least of all
/// (FR-031).
fn unanswered() -> Error {
    refusal(
        "DEPICTED_AS_REQUIRED",
        "Say whether the character is a woman, a man or something else: depictedAs WOMAN, MAN or SOMETHING_ELSE. Ask the person; don't guess.",
    )
}

impl Depicted {
    /// A row's two columns.
    pub fn from_row(depicted_as: Option<&str>, words: Option<String>) -> Option<Self> {
        Some(Self {
            depicted_as: DepictedAs::parse(depicted_as?)?,
            words,
        })
    }

    fn lead(&self) -> Option<&str> {
        match self.depicted_as {
            DepictedAs::Woman => Some("woman"),
            DepictedAs::Man => Some("man"),
            DepictedAs::SomethingElse => self
                .words
                .as_deref()
                .map(|w| w.trim().trim_end_matches('.')),
        }
        .filter(|lead| !lead.is_empty())
    }
}

/// The short description as the generator reads it: led by the answer,
/// unless it says it already or there is nothing to say (FR-010 to FR-012).
pub fn described(subject: &str, answer: Option<&Depicted>) -> String {
    let subject = subject.trim();
    let Some((answer, lead)) = answer.and_then(|a| Some((a, a.lead()?))) else {
        return subject.to_owned();
    };
    let said = match answer.depicted_as {
        DepictedAs::Woman => has_any(subject, &WORDS.woman),
        DepictedAs::Man => has_any(subject, &WORDS.man),
        DepictedAs::SomethingElse => has(subject, lead),
    };
    if said {
        subject.to_owned()
    } else {
        format!("{lead}, {subject}")
    }
}

/// Set when the description plainly says the opposite of the answer.
pub fn notice(subject: &str, answer: Option<&Depicted>) -> Option<&'static str> {
    let (own, other) = match answer?.depicted_as {
        DepictedAs::Woman => (&WORDS.woman, &WORDS.man),
        DepictedAs::Man => (&WORDS.man, &WORDS.woman),
        DepictedAs::SomethingElse => return None,
    };
    (!has_any(subject, own) && has_any(subject, other)).then_some(NOTICE)
}

#[derive(Default, Deserialize)]
struct Words {
    woman: Vec<String>,
    man: Vec<String>,
}

static WORDS: LazyLock<Words> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../config/depicted-words.json")).unwrap_or_else(
        |e| {
            tracing::error!(error = %e, "config/depicted-words.json does not parse");
            Words::default()
        },
    )
});

/// Lower-case words. An apostrophe stays inside its word, so that "the
/// lady's knight" does not say lady.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_owned())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether `text` has these words, whole and in this order.
fn has(text: &str, phrase: &str) -> bool {
    let (text, phrase) = (words(text), words(phrase));
    !phrase.is_empty() && text.windows(phrase.len()).any(|w| w == phrase)
}

fn has_any(text: &str, list: &[String]) -> bool {
    list.iter().any(|word| has(text, word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(depicted_as: DepictedAs, words: Option<&str>) -> Option<Depicted> {
        Some(Depicted {
            depicted_as,
            words: words.map(str::to_owned),
        })
    }

    fn asked(depicted_as: Option<DepictedAs>, words: Option<&str>) -> Asked {
        Asked {
            depicted_as,
            words: words.map(str::to_owned),
        }
    }

    fn code(e: Error) -> String {
        format!("{:?}", e.extensions.and_then(|x| x.get("code").cloned()))
    }

    #[test]
    fn the_answer_leads_a_description_that_does_not_say_it() {
        let red = "a tall big haired red head";
        assert_eq!(
            described(red, answer(DepictedAs::Woman, None).as_ref()),
            "woman, a tall big haired red head"
        );
        assert_eq!(
            described(red, answer(DepictedAs::Man, None).as_ref()),
            "man, a tall big haired red head"
        );
    }

    #[test]
    fn it_is_never_said_twice() {
        for subject in ["A tall Woman in plate.", "an old lady", "a girl of nine"] {
            assert_eq!(
                described(subject, answer(DepictedAs::Woman, None).as_ref()),
                subject
            );
        }
        assert_eq!(
            described("a wiry man", answer(DepictedAs::Man, None).as_ref()),
            "a wiry man"
        );
    }

    #[test]
    fn a_word_inside_another_or_about_somebody_else_does_not_count() {
        for subject in [
            "a human shaman",
            "the lady's bodyguard",
            "the lady\u{2019}s bodyguard",
        ] {
            assert_eq!(
                described(subject, answer(DepictedAs::Woman, None).as_ref()),
                format!("woman, {subject}")
            );
            assert_eq!(
                notice(subject, answer(DepictedAs::Man, None).as_ref()),
                None
            );
        }
    }

    #[test]
    fn nothing_is_added_without_an_answer_or_words() {
        let elf = "a slender elf";
        assert_eq!(described(elf, None), elf);
        assert_eq!(
            described(elf, answer(DepictedAs::SomethingElse, None).as_ref()),
            elf
        );
    }

    #[test]
    fn own_words_lead_unless_the_description_has_them() {
        let own = answer(DepictedAs::SomethingElse, Some("androgynous person."));
        assert_eq!(
            described("a slender elf", own.as_ref()),
            "androgynous person, a slender elf"
        );
        let said = "an Androgynous person with silver hair";
        assert_eq!(described(said, own.as_ref()), said);
    }

    #[test]
    fn only_the_opposite_word_brings_the_notice() {
        let woman = answer(DepictedAs::Woman, None);
        assert_eq!(notice("a bearded man", woman.as_ref()), Some(NOTICE));
        assert_eq!(notice("a woman as strong as any man", woman.as_ref()), None);
        assert_eq!(notice("a bearded dwarf", woman.as_ref()), None);
        assert_eq!(notice("a bearded man", None), None);
        let other = answer(DepictedAs::SomethingElse, Some("a spirit"));
        assert_eq!(notice("a man of smoke", other.as_ref()), None);
        // It never blocks: the answer still leads.
        assert_eq!(
            described("a bearded man", woman.as_ref()),
            "woman, a bearded man"
        );
    }

    #[test]
    fn a_request_is_read_or_refused() {
        let e = asked(None, None).required().expect_err("no answer");
        for choice in ["WOMAN", "MAN", "SOMETHING_ELSE", "Ask the person"] {
            assert!(e.message.contains(choice), "{choice}: {}", e.message);
        }
        assert!(code(e).contains("DEPICTED_AS_REQUIRED"));
        assert_eq!(asked(None, Some("  ")).read().expect("blank"), None);
        assert_eq!(
            asked(Some(DepictedAs::SomethingElse), Some(" a spirit "))
                .read()
                .expect("own words"),
            answer(DepictedAs::SomethingElse, Some("a spirit"))
        );
        let long = "x".repeat(MAX_DEPICTED_WORDS + 1);
        for refused in [
            asked(None, Some("a spirit")),
            asked(Some(DepictedAs::Woman), Some("a spirit")),
            asked(Some(DepictedAs::SomethingElse), Some(&long)),
        ] {
            let e = refused.read().expect_err("bad input");
            assert!(code(e).contains("BAD_INPUT"));
        }
    }

    #[test]
    fn the_word_list_is_read() {
        assert!(!WORDS.woman.is_empty() && !WORDS.man.is_empty());
    }
}
