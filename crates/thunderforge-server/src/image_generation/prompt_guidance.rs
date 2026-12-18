//! Spec 116: what a generator's model does with a "leave out" (negative)
//! description, and what to tell the person and their assistant about it.
//!
//! A key stores what its worker last said (`honoured`, `ignored`, or NULL
//! for not said); a job stores what the model expected to make it could do
//! (at admission) and then what the one that took it could do (at claim).

use async_graphql::Enum;
use thunderforge_imagegen::protocol::NegativePromptSupport;

/// The stored words.
pub const HONOURED: &str = "honoured";
pub const IGNORED: &str = "ignored";

/// What a model does with a "leave out" description, as GraphQL says it.
#[derive(Enum, Copy, Clone, Debug, Eq, PartialEq)]
#[graphql(name = "NegativePromptSupport")]
pub enum PromptCapability {
    /// The model uses it.
    Honoured,
    /// The model has no pass for it: ThunderForge does not send it.
    Ignored,
    /// The generator did not say (it predates this, or its workflow states
    /// nothing): it is sent, and may be ignored.
    Unknown,
}

impl PromptCapability {
    /// What a stored value means for one key that has said hello.
    pub fn of_stored(stored: Option<&str>) -> Self {
        match stored.and_then(NegativePromptSupport::parse) {
            Some(NegativePromptSupport::Honoured) => Self::Honoured,
            Some(NegativePromptSupport::Ignored) => Self::Ignored,
            None => Self::Unknown,
        }
    }

    /// What is stored on a job for it.
    pub fn stored(self) -> Option<&'static str> {
        match self {
            Self::Honoured => Some(NegativePromptSupport::Honoured.as_str()),
            Self::Ignored => Some(NegativePromptSupport::Ignored.as_str()),
            Self::Unknown => None,
        }
    }
}

/// How to steer a model that cannot leave things out. The dialog shows
/// these and assistants are given them, word for word.
pub const TIPS: [&str; 3] = [
    "Describe what should be in the picture: this model draws every thing you name.",
    "Keep things out of view with framing, such as \"close-up portrait, cropped at the shoulders\" or \"clean-shaven face\".",
    "Avoid \"no ...\" and \"without ...\": this model may draw what follows them.",
];

/// What several connected generators together offer: any that honours it
/// does (a request with "leave out" text goes to it); else any that did
/// not say makes it unknown; else it is ignored. None connected: `None`.
pub fn combine<'a>(stored: impl IntoIterator<Item = Option<&'a str>>) -> Option<PromptCapability> {
    let mut seen = None;
    for one in stored {
        let one = PromptCapability::of_stored(one);
        seen = Some(match (seen, one) {
            (_, PromptCapability::Honoured) | (Some(PromptCapability::Honoured), _) => {
                PromptCapability::Honoured
            }
            (_, PromptCapability::Unknown) | (Some(PromptCapability::Unknown), _) => {
                PromptCapability::Unknown
            }
            _ => PromptCapability::Ignored,
        });
    }
    seen
}

/// Whether a job's "leave out" text was (or will be) used: `None` when
/// there is none, or when it is not known.
pub fn used(negative_prompt: &str, support: Option<&str>) -> Option<bool> {
    if negative_prompt.trim().is_empty() {
        return None;
    }
    match support.and_then(NegativePromptSupport::parse)? {
        NegativePromptSupport::Honoured => Some(true),
        NegativePromptSupport::Ignored => Some(false),
    }
}

/// What the requester is told when their "leave out" text is not used.
pub fn notice(
    negative_prompt: &str,
    support: Option<&str>,
    model_label: Option<&str>,
) -> Option<String> {
    if used(negative_prompt, support) != Some(false) {
        return None;
    }
    let model = model_label
        .map(|m| m.trim())
        .filter(|m| !m.is_empty())
        .unwrap_or("This generator's model");
    Some(format!(
        "Your \"leave out\" text is not used: {model} cannot leave things out, so it was not sent. {}",
        TIPS[0]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_generators_combine_to_the_best_promise_they_can_keep() {
        use PromptCapability::*;
        assert_eq!(combine([]), None);
        assert_eq!(combine([Some("ignored")]), Some(Ignored));
        assert_eq!(combine([Some("ignored"), None]), Some(Unknown));
        assert_eq!(combine([None, Some("ignored")]), Some(Unknown));
        assert_eq!(combine([Some("ignored"), Some("honoured")]), Some(Honoured));
        assert_eq!(combine([None, Some("honoured"), None]), Some(Honoured));
        assert_eq!(combine([Some("garbage")]), Some(Unknown));
    }

    #[test]
    fn used_only_says_something_about_text_that_was_given() {
        assert_eq!(used("", Some("ignored")), None);
        assert_eq!(used("  ", Some("honoured")), None);
        assert_eq!(used("beard", Some("honoured")), Some(true));
        assert_eq!(used("beard", Some("ignored")), Some(false));
        assert_eq!(used("beard", None), None);
    }

    #[test]
    fn the_notice_names_the_model_and_says_what_to_do_instead() {
        let said = notice("beard", Some("ignored"), Some("FLUX.1 [schnell] fp8")).unwrap();
        assert!(
            said.contains("FLUX.1 [schnell] fp8 cannot leave things out"),
            "{said}"
        );
        assert!(said.contains(TIPS[0]), "{said}");
        let unnamed = notice("beard", Some("ignored"), None).unwrap();
        assert!(unnamed.starts_with("Your \"leave out\" text is not used: This generator's model"));
        assert_eq!(notice("beard", Some("honoured"), None), None);
        assert_eq!(notice("", Some("ignored"), None), None);
        assert_eq!(notice("beard", None, None), None);
    }

    #[test]
    fn stored_values_round_trip() {
        for c in [
            PromptCapability::Honoured,
            PromptCapability::Ignored,
            PromptCapability::Unknown,
        ] {
            assert_eq!(PromptCapability::of_stored(c.stored()), c);
        }
    }
}
