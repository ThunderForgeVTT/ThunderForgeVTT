//! Spec 127 T005: every refusal's reason, status, headers and body
//! (contracts/refusals.md), and that rendering one counts it.

use axum::body::to_bytes;
use axum::http::StatusCode;

use super::refusal::{Refusal, RefusalReason, refusal_count};

#[test]
fn the_reasons_are_exactly_the_contracts_fixed_list() {
    let names: Vec<&str> = RefusalReason::ALL.iter().map(|r| r.as_str()).collect();
    assert_eq!(
        names,
        [
            "body_size",
            "busy",
            "timeout",
            "db_unavailable",
            "literal_nesting",
            "depth",
            "complexity",
            "aliases",
            "fields",
            "subscriptions",
            "ws_message",
            "nesting",
            "image_limits",
        ]
    );
}

async fn render(
    reason: RefusalReason,
    limit: u64,
) -> (StatusCode, Option<String>, serde_json::Value) {
    let response = Refusal::new(reason, limit).into_response();
    let status = response.status();
    let retry = response
        .headers()
        .get("retry-after")
        .map(|v| v.to_str().expect("ascii").to_string());
    let body = to_bytes(response.into_body(), 1 << 16).await.expect("body");
    (status, retry, serde_json::from_slice(&body).expect("json"))
}

#[tokio::test]
async fn http_refusals_render_their_status_retry_after_and_body() {
    let (status, retry, body) = render(RefusalReason::BodySize, 1_048_576).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(retry, None);
    assert_eq!(
        body,
        serde_json::json!({"error": "body_size", "limit": 1_048_576})
    );

    let (status, retry, body) = render(RefusalReason::Busy, 256).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(retry.as_deref(), Some("1"));
    assert_eq!(body, serde_json::json!({"error": "busy"}));

    let (status, retry, body) = render(RefusalReason::Timeout, 30).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(retry, None);
    assert_eq!(body, serde_json::json!({"error": "timeout"}));

    let (status, retry, body) = render(RefusalReason::DbUnavailable, 0).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(retry.as_deref(), Some("1"));
    assert_eq!(body, serde_json::json!({"error": "db_unavailable"}));
}

#[tokio::test]
async fn a_graphql_budget_rendered_over_http_is_a_graphql_error() {
    let (status, _, body) = render(RefusalReason::Depth, 8).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["errors"][0]["extensions"]["code"], "BUDGET_EXCEEDED");
    assert_eq!(body["errors"][0]["extensions"]["budget"], "depth");
    assert_eq!(body["errors"][0]["extensions"]["limit"], 8);
}

#[test]
fn graphql_refusals_carry_the_code_budget_and_limit() {
    for (reason, limit) in [
        (RefusalReason::LiteralNesting, 16),
        (RefusalReason::Depth, 8),
        (RefusalReason::Complexity, 200),
        (RefusalReason::Aliases, 10),
        (RefusalReason::Fields, 300),
        (RefusalReason::Subscriptions, 64),
    ] {
        let error = Refusal::new(reason, limit).graphql_error();
        let json = serde_json::to_value(&error).expect("serialises");
        assert_eq!(json["extensions"]["code"], "BUDGET_EXCEEDED", "{reason:?}");
        assert_eq!(json["extensions"]["budget"], reason.as_str());
        assert_eq!(json["extensions"]["limit"], limit);
        assert!(
            error.message.contains(&format!("({limit})")),
            "the message names the limit: {}",
            error.message
        );
    }
    let depth = Refusal::new(RefusalReason::Depth, 8).graphql_error();
    assert_eq!(depth.message, "The query exceeds the depth budget (8).");
}

#[tokio::test]
async fn rendering_a_refusal_counts_it_by_reason() {
    let _lock = super::COUNTER_TEST_LOCK.lock().await;
    for reason in RefusalReason::ALL {
        let before = refusal_count(reason);
        if reason.is_graphql() {
            let _ = Refusal::new(reason, 1).graphql_error();
        } else {
            let _ = Refusal::new(reason, 1).into_response();
        }
        assert_eq!(refusal_count(reason), before + 1, "{reason:?}");
    }
    // `count()` alone, for surfaces that render their own shape.
    let before = refusal_count(RefusalReason::Nesting);
    Refusal::new(RefusalReason::Nesting, 64).count();
    assert_eq!(refusal_count(RefusalReason::Nesting), before + 1);
}
