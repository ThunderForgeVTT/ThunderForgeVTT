//! The workflows the local AI suite ships load, and fill, with the loader the
//! worker uses (spec 112, T049).

use thunderforge_imagegen::imagegen::workflow::{Fill, Workflow};
use thunderforge_imagegen::protocol::NegativePromptSupport;
use thunderforge_imagegen::statement::negative_prompt;

const FLUX: &[u8] =
    include_bytes!("../../../apps/thunderforge-local-ai/workflows/flux1-schnell-fp8.api.json");
const QWEN: &[u8] =
    include_bytes!("../../../apps/thunderforge-local-ai/workflows/qwen-image-fp8.api.json");

fn fill() -> Fill<'static> {
    Fill {
        prompt: "a crowned stag in a misty forest",
        negative_prompt: "blurry",
        seed: 1234,
        width: 832,
        height: 1216,
    }
}

/// Every whole-string `$` value left after filling: none should remain.
fn leftover_placeholders(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) if s.starts_with('$') => out.push(s.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| leftover_placeholders(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| leftover_placeholders(v, out)),
        _ => {}
    }
}

fn check(bytes: &[u8], output_node: &str, prompt_node: &str, sampler: &str, latent: &str) {
    let workflow = Workflow::load(bytes, None).expect("the shipped workflow loads");
    assert_eq!(workflow.output_node(), output_node);
    assert!(workflow.fingerprint().starts_with("sha256:"));
    let filled = workflow.fill(&fill());
    assert_eq!(
        filled[prompt_node]["inputs"]["text"],
        "a crowned stag in a misty forest"
    );
    assert_eq!(filled[sampler]["inputs"]["seed"], 1234);
    assert_eq!(filled[latent]["inputs"]["width"], 832);
    assert_eq!(filled[latent]["inputs"]["height"], 1216);
    let mut left = Vec::new();
    leftover_placeholders(&filled, &mut left);
    assert!(left.is_empty(), "unfilled placeholders: {left:?}");
}

#[test]
fn flux1_schnell_fp8_loads_and_fills() {
    check(FLUX, "7", "2", "5", "4");
}

#[test]
fn qwen_image_fp8_loads_and_fills() {
    check(QWEN, "10", "5", "8", "7");
}

/// Spec 116: FLUX.1 [schnell] runs at guidance 1.0, so it has no pass for a
/// "leave out" description; Qwen-Image runs at 2.5 and uses one.
#[test]
fn the_shipped_workflows_state_what_they_do_with_leave_out_text() {
    let flux = Workflow::load(FLUX, None).unwrap();
    assert_eq!(
        negative_prompt(&flux),
        Ok(Some(NegativePromptSupport::Ignored))
    );
    let qwen = Workflow::load(QWEN, None).unwrap();
    assert_eq!(
        negative_prompt(&qwen),
        Ok(Some(NegativePromptSupport::Honoured))
    );
}
