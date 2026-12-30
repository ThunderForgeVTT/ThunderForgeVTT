//! A workflow file's own statement about "leave out" text (spec 116):
//! `"_thunderforge": {"negativePrompt": "honoured" | "ignored"}`, beside the
//! nodes. The shared loader keeps it as metadata, so ComfyUI never sees it.

use mbr_imagegen::workflow::Workflow;
use serde_json::Value;

use crate::protocol::NegativePromptSupport;

/// The entry's name in the file.
pub const STATEMENT: &str = "_thunderforge";

/// What the workflow says its model does with a "leave out" description.
/// `Ok(None)` when it says nothing; a statement that cannot be read is an
/// error naming the entry, never a guess.
pub fn negative_prompt(workflow: &Workflow) -> Result<Option<NegativePromptSupport>, String> {
    let Some(statement) = workflow.metadata().get(STATEMENT) else {
        return Ok(None);
    };
    let refuse = |what: String| {
        Err(format!(
            "the workflow's \"{STATEMENT}\" entry is not understood ({what}); write \
             {{\"negativePrompt\": \"honoured\"}} or {{\"negativePrompt\": \"ignored\"}}"
        ))
    };
    let Value::Object(entries) = statement else {
        return refuse("not an object".into());
    };
    match entries.get("negativePrompt") {
        None => Ok(None),
        Some(Value::String(word)) => match NegativePromptSupport::parse(word) {
            Some(support) => Ok(Some(support)),
            None => refuse(format!("negativePrompt {word:?}")),
        },
        Some(_) => refuse("negativePrompt is not a word".into()),
    }
}

#[cfg(test)]
mod tests {
    use mbr_imagegen::workflow::Fill;

    use super::*;

    fn flow(statement: &str) -> Workflow {
        let file = format!(
            r#"{{{statement}
              "6": {{"class_type": "CLIPTextEncode", "inputs": {{"text": "$prompt"}}}},
              "9": {{"class_type": "SaveImage", "inputs": {{"images": ["6", 0]}}}}}}"#
        );
        Workflow::load(file.as_bytes(), None).unwrap()
    }

    #[test]
    fn reads_the_statement_and_comfyui_never_sees_it() {
        let ignored = flow(r#""_thunderforge": {"negativePrompt": "ignored"},"#);
        assert_eq!(
            negative_prompt(&ignored),
            Ok(Some(NegativePromptSupport::Ignored))
        );
        let filled = ignored.fill(&Fill {
            prompt: "a stag",
            negative_prompt: "",
            seed: 1,
            width: 8,
            height: 8,
        });
        assert!(filled.get(STATEMENT).is_none(), "{filled}");
        let honoured = flow(r#""_thunderforge": {"negativePrompt": "honoured"},"#);
        assert_eq!(
            negative_prompt(&honoured),
            Ok(Some(NegativePromptSupport::Honoured))
        );
    }

    #[test]
    fn no_statement_is_unknown() {
        assert_eq!(negative_prompt(&flow("")), Ok(None));
        assert_eq!(negative_prompt(&flow(r#""_thunderforge": {},"#)), Ok(None));
    }

    #[test]
    fn a_malformed_statement_is_refused_by_name() {
        for bad in [
            r#""ignored""#,
            r#"{"negativePrompt": "sometimes"}"#,
            r#"{"negativePrompt": 1}"#,
        ] {
            let err = negative_prompt(&flow(&format!(r#""_thunderforge": {bad},"#))).unwrap_err();
            assert!(err.contains("_thunderforge"), "{bad}: {err}");
        }
    }
}
