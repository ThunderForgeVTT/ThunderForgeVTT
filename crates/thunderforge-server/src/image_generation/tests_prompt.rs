//! Spec 116: a generator says whether its model uses "leave out" text; the
//! server keeps it, tells the person and their assistant, routes such
//! requests to a generator that uses it, and never passes the text to one
//! that does not. A child of `tests`, for its helpers.

use super::super::graphql::{ImageGenerationJob, LocalAiKey, status};
use super::super::prompt_guidance::{PromptCapability, TIPS};
use super::*;
use crate::mcp::tools::McpSurface;

/// A second key of `user`'s, named `name`, seen just now.
async fn key_named(state: &AppState, user: Uuid, name: &str) -> (Uuid, String) {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let (row, secret) = worker_keys::create(&mut conn, user, name)
        .await
        .unwrap()
        .unwrap();
    (row.id, secret)
}

/// The worker's hello, saying `negative` about its model (or nothing).
async fn hello(state: &AppState, key: &str, negative: Option<&str>, capacity: u8) {
    let mut body = json!({
        "version": "0.2.0", "capabilities": ["image_generation"],
        "modelLabel": "FLUX.1 [schnell] fp8", "capacity": capacity
    });
    if let Some(word) = negative {
        body["negativePrompt"] = json!(word);
    }
    let (status, body) = call(state, "POST", "/local-ai/hello", Some(key), body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

fn with_leave_out(actor: Uuid, prompt: &str, negative: &str) -> Request {
    Request {
        negative_prompt: Some(negative.to_owned()),
        ..portrait(actor, prompt)
    }
}

async fn claim(state: &AppState, key: &str) -> Value {
    let (status, body) = call(state, "POST", "/local-ai/claim", Some(key), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["job"].clone()
}

async fn key_of(state: &AppState, user: Uuid, id: Uuid) -> LocalAiKey {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    let row = worker_keys::list(&mut conn, user)
        .await
        .unwrap()
        .into_iter()
        .find(|k| k.id == id)
        .expect("the key");
    LocalAiKey::from_row(row, None)
}

async fn job(state: &AppState, id: Uuid) -> ImageGenerationJob {
    let mut conn = crate::db::acquire(&state.pg).await.unwrap();
    jobs::load(&mut conn, id).await.unwrap().unwrap().into()
}

fn many_at_once() -> Vec<(&'static str, Option<&'static str>)> {
    let mut vars = on();
    vars.retain(|(k, _)| *k != "THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER");
    vars.push(("THUNDERFORGE_IMAGEGEN_MAX_IN_FLIGHT_PER_USER", Some("4")));
    vars
}

// ── US3: the generator says what its model does ────────────────────────

#[test]
fn the_hello_stores_what_the_model_does_and_an_old_hello_is_unknown() {
    with(&on(), || async {
        let t = table();
        let (flux, flux_secret) = key_named(&t.state, t.gm, "flux").await;
        let (qwen, qwen_secret) = key_named(&t.state, t.gm, "qwen").await;
        let (old, old_secret) = key_named(&t.state, t.gm, "old").await;
        let (never, _) = key_named(&t.state, t.gm, "never").await;
        hello(&t.state, &flux_secret, Some("ignored"), 1).await;
        hello(&t.state, &qwen_secret, Some("honoured"), 1).await;
        hello(&t.state, &old_secret, None, 1).await;
        let read = |k: LocalAiKey| k.reported_negative_prompt;
        assert_eq!(
            read(key_of(&t.state, t.gm, flux).await),
            Some(PromptCapability::Ignored)
        );
        assert_eq!(
            read(key_of(&t.state, t.gm, qwen).await),
            Some(PromptCapability::Honoured)
        );
        assert_eq!(
            read(key_of(&t.state, t.gm, old).await),
            Some(PromptCapability::Unknown)
        );
        assert_eq!(read(key_of(&t.state, t.gm, never).await), None);

        // A worker that changes its workflow says so on its next hello.
        hello(&t.state, &flux_secret, None, 1).await;
        assert_eq!(
            read(key_of(&t.state, t.gm, flux).await),
            Some(PromptCapability::Unknown)
        );
    });
}

// ── US2: the availability answer, the request, the claim ───────────────

#[test]
fn the_status_reports_what_the_connected_generators_do_with_the_tips() {
    with(&on(), || async {
        let t = table();
        let none = status(&t.state, t.gm).await.unwrap();
        assert_eq!(none.negative_prompt, None);

        let (_, flux) = key_named(&t.state, t.gm, "flux").await;
        hello(&t.state, &flux, Some("ignored"), 1).await;
        let ignored = status(&t.state, t.gm).await.unwrap();
        assert_eq!(ignored.negative_prompt, Some(PromptCapability::Ignored));
        assert_eq!(ignored.prompt_tips, TIPS.map(str::to_owned).to_vec());
        assert_eq!(ignored.prompt_tips.len(), 3);

        let (_, old) = key_named(&t.state, t.gm, "old").await;
        hello(&t.state, &old, None, 1).await;
        let unknown = status(&t.state, t.gm).await.unwrap();
        assert_eq!(unknown.negative_prompt, Some(PromptCapability::Unknown));
        assert!(unknown.prompt_tips.is_empty());

        let (_, qwen) = key_named(&t.state, t.gm, "qwen").await;
        hello(&t.state, &qwen, Some("honoured"), 1).await;
        let honoured = status(&t.state, t.gm).await.unwrap();
        assert_eq!(honoured.negative_prompt, Some(PromptCapability::Honoured));
        assert!(honoured.prompt_tips.is_empty());
    });
}

#[test]
fn leave_out_text_for_a_model_that_ignores_it_is_kept_said_and_never_sent() {
    with(&on(), || async {
        let t = table();
        let (_, flux) = key_named(&t.state, t.gm, "flux").await;
        hello(&t.state, &flux, Some("ignored"), 1).await;
        let asked = admit(
            &t.state,
            &person(t.gm),
            with_leave_out(t.actor, "a smith at her forge", "beard, text"),
        )
        .await
        .unwrap();
        // The response already says it will not be used.
        let answer: ImageGenerationJob = asked.into();
        assert_eq!(answer.generation.negative_prompt, "beard, text");
        assert_eq!(answer.generation.negative_prompt_used, Some(false));
        let notice = answer.notice.clone().expect("a notice");
        assert!(notice.contains("not used"), "{notice}");

        let claimed = claim(&t.state, &flux).await;
        assert_eq!(claimed["id"], json!(answer.id));
        assert_eq!(claimed["negativePrompt"], "", "never passed to the model");
        let kept = job(&t.state, answer.id).await;
        assert_eq!(kept.generation.negative_prompt, "beard, text");
        assert_eq!(kept.generation.negative_prompt_used, Some(false));
        // Once a generator has it, the notice names its model.
        let notice = kept.notice.expect("a notice");
        assert!(notice.contains("FLUX.1 [schnell] fp8"), "{notice}");
    });
}

#[test]
fn without_leave_out_text_there_is_nothing_to_say() {
    with(&on(), || async {
        let t = table();
        let (_, flux) = key_named(&t.state, t.gm, "flux").await;
        hello(&t.state, &flux, Some("ignored"), 1).await;
        let asked = admit(
            &t.state,
            &person(t.gm),
            with_leave_out(t.actor, "a smith", "   "),
        )
        .await
        .unwrap();
        let answer: ImageGenerationJob = asked.into();
        assert_eq!(answer.generation.negative_prompt, "");
        assert_eq!(answer.generation.negative_prompt_used, None);
        assert_eq!(answer.notice, None);
    });
}

#[test]
fn a_model_that_honours_it_gets_the_text_and_an_unknown_one_gets_it_too() {
    with(&on(), || async {
        let t = table();
        let (_, old) = key_named(&t.state, t.gm, "old").await;
        hello(&t.state, &old, None, 1).await;
        let asked = admit(
            &t.state,
            &person(t.gm),
            with_leave_out(t.actor, "a smith", "beard"),
        )
        .await
        .unwrap();
        let answer: ImageGenerationJob = asked.into();
        assert_eq!(answer.generation.negative_prompt_used, None);
        assert_eq!(answer.notice, None);
        let claimed = claim(&t.state, &old).await;
        assert_eq!(claimed["negativePrompt"], "beard", "passed on, as before");

        let other = table();
        let (_, qwen) = key_named(&other.state, other.gm, "qwen").await;
        hello(&other.state, &qwen, Some("honoured"), 1).await;
        let asked = admit(
            &other.state,
            &person(other.gm),
            with_leave_out(other.actor, "a smith", "beard"),
        )
        .await
        .unwrap();
        let claimed = claim(&other.state, &qwen).await;
        assert_eq!(claimed["negativePrompt"], "beard");
        let used = job(&other.state, asked.id).await;
        assert_eq!(used.generation.negative_prompt_used, Some(true));
        assert_eq!(used.notice, None);
    });
}

#[test]
fn leave_out_requests_go_to_a_free_generator_that_honours_them() {
    with(&many_at_once(), || async {
        let t = table();
        let (_, flux) = key_named(&t.state, t.gm, "flux").await;
        let (_, qwen) = key_named(&t.state, t.gm, "qwen").await;
        hello(&t.state, &flux, Some("ignored"), 2).await;
        hello(&t.state, &qwen, Some("honoured"), 1).await;

        let first = admit(
            &t.state,
            &person(t.gm),
            with_leave_out(t.actor, "the first", "beard"),
        )
        .await
        .unwrap();
        let second = admit(&t.state, &person(t.gm), portrait(t.actor, "the second"))
            .await
            .unwrap();
        // Promised at admission: one of the generators uses it.
        let promised: ImageGenerationJob = first.clone().into();
        assert_eq!(promised.notice, None);

        // FLUX passes over the leave-out job while Qwen is free.
        let by_flux = claim(&t.state, &flux).await;
        assert_eq!(by_flux["id"], json!(second.id));
        let by_qwen = claim(&t.state, &qwen).await;
        assert_eq!(by_qwen["id"], json!(first.id));
        assert_eq!(by_qwen["negativePrompt"], "beard");

        // Qwen is full now: FLUX takes the next one, without the text.
        let third = admit(
            &t.state,
            &person(t.gm),
            with_leave_out(t.actor, "the third", "text"),
        )
        .await
        .unwrap();
        let by_flux = claim(&t.state, &flux).await;
        assert_eq!(by_flux["id"], json!(third.id));
        assert_eq!(by_flux["negativePrompt"], "");
        let dropped = job(&t.state, third.id).await;
        assert_eq!(dropped.generation.negative_prompt, "text");
        assert_eq!(dropped.generation.negative_prompt_used, Some(false));
        assert!(dropped.notice.is_some());
    });
}

#[test]
fn the_tool_descriptions_tell_an_assistant_to_check_first() {
    let state = test_app_state();
    let schema = super::mcp::schema(&state);
    let surface = McpSurface::from_sdl(&schema.sdl()).unwrap();
    let status_tool = surface.tool("imageGenerationStatus").expect("a tool");
    let words = status_tool.description.clone().unwrap_or_default();
    assert!(words.contains("negativePrompt"), "{words}");
    assert!(words.contains("promptTips"), "{words}");
    let generate = surface.tool("generateImage").expect("a tool");
    let words = generate.description.clone().unwrap_or_default();
    assert!(words.contains("negativePrompt"), "{words}");
    assert!(words.contains("notice"), "{words}");
}
