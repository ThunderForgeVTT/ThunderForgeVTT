//! ComfyUI API-format workflows with `$` placeholders (research R7).
//!
//! A placeholder is a whole JSON string value: `"$prompt"` (required),
//! `"$negative_prompt"`, `"$seed"`, `"$width"`, `"$height"`. Filling one
//! replaces that value in the *parsed* tree with a typed value, so a
//! description holding quotes, braces or `$seed` stays one string and can
//! never change the workflow's shape.

use serde_json::{Map, Value};

use crate::protocol::NegativePromptSupport;
use crate::sha256_fingerprint;

/// Spec 116: the top-level entry where a workflow states what its model
/// does with a "leave out" description:
/// `"_thunderforge": {"negativePrompt": "honoured" | "ignored"}`. It is not
/// a ComfyUI node and is removed before the workflow is filled.
pub const STATEMENT: &str = "_thunderforge";

pub const PROMPT: &str = "$prompt";
pub const NEGATIVE_PROMPT: &str = "$negative_prompt";
pub const SEED: &str = "$seed";
pub const WIDTH: &str = "$width";
pub const HEIGHT: &str = "$height";

/// The node class ComfyUI saves pictures with.
pub const SAVE_IMAGE: &str = "SaveImage";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkflowError {
    #[error("the workflow file is not JSON")]
    NotJson,
    #[error(
        "the workflow is not in ComfyUI's API format (export it with \"Save (API Format)\"): {0}"
    )]
    NotApiFormat(String),
    #[error("the workflow has no \"$prompt\" placeholder")]
    NoPrompt,
    #[error("the workflow has no SaveImage node; name its output node")]
    NoOutputNode,
    #[error("the workflow has several SaveImage nodes; name the one to use")]
    SeveralOutputNodes,
    #[error("the workflow has no node {0:?}")]
    UnknownOutputNode(String),
    #[error(
        "the workflow's \"_thunderforge\" entry is not understood ({0}); write {{\"negativePrompt\": \"honoured\"}} or {{\"negativePrompt\": \"ignored\"}}"
    )]
    BadStatement(String),
}

/// A loaded workflow, ready to fill.
#[derive(Debug, Clone, PartialEq)]
pub struct Workflow {
    tree: Map<String, Value>,
    fingerprint: String,
    output_node: String,
    negative_prompt: Option<NegativePromptSupport>,
}

/// The values a filled workflow takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fill<'a> {
    pub prompt: &'a str,
    pub negative_prompt: &'a str,
    pub seed: u64,
    pub width: u32,
    pub height: u32,
}

impl Workflow {
    /// Parses and checks a workflow file. `output_node` names the node whose
    /// images are the result; without it, the one `SaveImage` node is.
    pub fn load(bytes: &[u8], output_node: Option<&str>) -> Result<Self, WorkflowError> {
        let value: Value = serde_json::from_slice(bytes).map_err(|_| WorkflowError::NotJson)?;
        let Value::Object(mut tree) = value else {
            return Err(WorkflowError::NotApiFormat("not an object of nodes".into()));
        };
        let negative_prompt = match tree.remove(STATEMENT) {
            None => None,
            Some(statement) => read_statement(&statement)?,
        };
        if tree.is_empty() {
            return Err(WorkflowError::NotApiFormat("no nodes".into()));
        }
        for (id, node) in &tree {
            let is_node = node.as_object().is_some_and(|n| {
                n.get("class_type").is_some_and(Value::is_string) && n.contains_key("inputs")
            });
            if !is_node {
                return Err(WorkflowError::NotApiFormat(format!(
                    "node {id:?} has no class_type and inputs"
                )));
            }
        }
        if !contains_placeholder(&Value::Object(tree.clone()), PROMPT) {
            return Err(WorkflowError::NoPrompt);
        }
        let output_node = match output_node {
            Some(id) if tree.contains_key(id) => id.to_owned(),
            Some(id) => return Err(WorkflowError::UnknownOutputNode(id.to_owned())),
            None => {
                let mut saves = tree.iter().filter(|(_, node)| {
                    node.get("class_type").and_then(Value::as_str) == Some(SAVE_IMAGE)
                });
                match (saves.next(), saves.next()) {
                    (Some((id, _)), None) => id.clone(),
                    (None, _) => return Err(WorkflowError::NoOutputNode),
                    (Some(_), Some(_)) => return Err(WorkflowError::SeveralOutputNodes),
                }
            }
        };
        Ok(Self {
            tree,
            fingerprint: sha256_fingerprint(bytes),
            output_node,
            negative_prompt,
        })
    }

    /// `sha256:<hex>` of the file.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// What the workflow states its model does with a "leave out"
    /// description; `None` when it states nothing.
    pub fn negative_prompt(&self) -> Option<NegativePromptSupport> {
        self.negative_prompt
    }

    /// The node whose images are the result.
    pub fn output_node(&self) -> &str {
        &self.output_node
    }

    /// The workflow with every placeholder replaced by its typed value.
    pub fn fill(&self, values: &Fill<'_>) -> Value {
        let mut tree = Value::Object(self.tree.clone());
        replace(&mut tree, values);
        tree
    }
}

fn read_statement(statement: &Value) -> Result<Option<NegativePromptSupport>, WorkflowError> {
    let Value::Object(entries) = statement else {
        return Err(WorkflowError::BadStatement("not an object".into()));
    };
    match entries.get("negativePrompt") {
        None => Ok(None),
        Some(Value::String(word)) => NegativePromptSupport::parse(word)
            .map(Some)
            .ok_or_else(|| WorkflowError::BadStatement(format!("negativePrompt {word:?}"))),
        Some(_) => Err(WorkflowError::BadStatement(
            "negativePrompt is not a word".into(),
        )),
    }
}

fn contains_placeholder(value: &Value, name: &str) -> bool {
    match value {
        Value::String(s) => s == name,
        Value::Array(items) => items.iter().any(|v| contains_placeholder(v, name)),
        Value::Object(map) => map.values().any(|v| contains_placeholder(v, name)),
        _ => false,
    }
}

fn replace(value: &mut Value, values: &Fill<'_>) {
    match value {
        Value::String(s) => {
            let filled = match s.as_str() {
                PROMPT => Value::String(values.prompt.to_owned()),
                NEGATIVE_PROMPT => Value::String(values.negative_prompt.to_owned()),
                SEED => Value::from(values.seed),
                WIDTH => Value::from(values.width),
                HEIGHT => Value::from(values.height),
                _ => return,
            };
            *value = filled;
        }
        Value::Array(items) => items.iter_mut().for_each(|v| replace(v, values)),
        Value::Object(map) => map.values_mut().for_each(|v| replace(v, values)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::NegativePromptSupport;

    const FLOW: &str = r#"{
      "3": {"class_type": "KSampler", "inputs": {"seed": "$seed", "steps": 4, "model": ["4", 0]}},
      "5": {"class_type": "EmptyLatentImage", "inputs": {"width": "$width", "height": "$height", "batch_size": 1}},
      "6": {"class_type": "CLIPTextEncode", "inputs": {"text": "$prompt"}},
      "7": {"class_type": "CLIPTextEncode", "inputs": {"text": "$negative_prompt"}},
      "9": {"class_type": "SaveImage", "inputs": {"filename_prefix": "tf"}}
    }"#;

    fn fill(prompt: &str) -> Fill<'_> {
        Fill {
            prompt,
            negative_prompt: "blurry",
            seed: 42,
            width: 832,
            height: 1216,
        }
    }

    /// The tree's shape: every path to a leaf, without the leaves.
    fn shape(value: &Value, path: String, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => map
                .iter()
                .for_each(|(k, v)| shape(v, format!("{path}/{k}"), out)),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .for_each(|(i, v)| shape(v, format!("{path}/{i}"), out)),
            _ => out.push(path),
        }
    }

    #[test]
    fn fills_typed_values() {
        let flow = Workflow::load(FLOW.as_bytes(), None).unwrap();
        let filled = flow.fill(&fill("a crowned stag"));
        assert_eq!(filled["6"]["inputs"]["text"], "a crowned stag");
        assert_eq!(filled["7"]["inputs"]["text"], "blurry");
        assert_eq!(filled["3"]["inputs"]["seed"], 42);
        assert_eq!(filled["5"]["inputs"]["width"], 832);
        assert_eq!(filled["5"]["inputs"]["height"], 1216);
        assert_eq!(filled["3"]["inputs"]["steps"], 4);
        assert_eq!(flow.output_node(), "9");
        assert!(flow.fingerprint().starts_with("sha256:"));
    }

    #[test]
    fn a_hostile_prompt_cannot_change_the_tree() {
        let flow = Workflow::load(FLOW.as_bytes(), None).unwrap();
        let hostile = r#"x", "inputs": {}}, "99": {"class_type": "Evil"} $seed $width }"#;
        let plain = flow.fill(&fill("plain"));
        let filled = flow.fill(&fill(hostile));
        let (mut a, mut b) = (Vec::new(), Vec::new());
        shape(&plain, String::new(), &mut a);
        shape(&filled, String::new(), &mut b);
        assert_eq!(a, b);
        assert_eq!(filled["6"]["inputs"]["text"], hostile);
        // `$seed` inside a description is text, not a placeholder.
        let seed_only = flow.fill(&fill("$seed"));
        assert_eq!(seed_only["6"]["inputs"]["text"], "$seed");
    }

    fn with_statement(statement: &str) -> String {
        FLOW.replacen('{', &format!("{{\n  \"_thunderforge\": {statement},"), 1)
    }

    #[test]
    fn reads_and_strips_the_capability_statement() {
        let flow = Workflow::load(
            with_statement(r#"{"negativePrompt": "ignored"}"#).as_bytes(),
            None,
        )
        .unwrap();
        assert_eq!(flow.negative_prompt(), Some(NegativePromptSupport::Ignored));
        let filled = flow.fill(&fill("a crowned stag"));
        assert!(filled.get(STATEMENT).is_none(), "ComfyUI never sees it");
        assert_eq!(filled["6"]["inputs"]["text"], "a crowned stag");
        let honoured = Workflow::load(
            with_statement(r#"{"negativePrompt": "honoured"}"#).as_bytes(),
            None,
        )
        .unwrap();
        assert_eq!(
            honoured.negative_prompt(),
            Some(NegativePromptSupport::Honoured)
        );
    }

    #[test]
    fn no_statement_is_unknown() {
        let flow = Workflow::load(FLOW.as_bytes(), None).unwrap();
        assert_eq!(flow.negative_prompt(), None);
        let empty = Workflow::load(with_statement("{}").as_bytes(), None).unwrap();
        assert_eq!(empty.negative_prompt(), None);
    }

    #[test]
    fn a_malformed_statement_is_refused_by_name() {
        for bad in [
            r#""ignored""#,
            r#"{"negativePrompt": "sometimes"}"#,
            r#"{"negativePrompt": 1}"#,
        ] {
            let err = Workflow::load(with_statement(bad).as_bytes(), None).unwrap_err();
            assert!(
                matches!(err, WorkflowError::BadStatement(_)),
                "{bad}: {err:?}"
            );
            assert!(err.to_string().contains("_thunderforge"), "{err}");
        }
    }

    #[test]
    fn refuses_what_it_cannot_use() {
        assert_eq!(Workflow::load(b"{nope", None), Err(WorkflowError::NotJson));
        assert!(matches!(
            Workflow::load(br#"{"nodes": [], "links": []}"#, None),
            Err(WorkflowError::NotApiFormat(_))
        ));
        let no_prompt = FLOW.replace("\"$prompt\"", "\"fixed\"");
        assert_eq!(
            Workflow::load(no_prompt.as_bytes(), None),
            Err(WorkflowError::NoPrompt)
        );
        let no_save = FLOW.replace("SaveImage", "PreviewImage");
        assert_eq!(
            Workflow::load(no_save.as_bytes(), None),
            Err(WorkflowError::NoOutputNode)
        );
        let two = FLOW.replace(
            r#""9": {"#,
            r#""10": {"class_type": "SaveImage", "inputs": {}}, "9": {"#,
        );
        assert_eq!(
            Workflow::load(two.as_bytes(), None),
            Err(WorkflowError::SeveralOutputNodes)
        );
        assert_eq!(
            Workflow::load(two.as_bytes(), Some("10"))
                .unwrap()
                .output_node(),
            "10"
        );
        assert_eq!(
            Workflow::load(FLOW.as_bytes(), Some("77")),
            Err(WorkflowError::UnknownOutputNode("77".into()))
        );
    }
}
