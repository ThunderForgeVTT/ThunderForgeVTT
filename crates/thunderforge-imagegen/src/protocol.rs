//! The worker routes' wire types (contracts/worker-protocol.md §1), shared by
//! the server and the worker so the two cannot drift.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Where the routes live, under the server's origin.
pub const ROUTE_PREFIX: &str = "/api/local-ai";
pub const HELLO: &str = "/api/local-ai/hello";
pub const CLAIM: &str = "/api/local-ai/claim";

/// `/api/local-ai/jobs/{id}/progress`.
pub fn progress_path(job_id: Uuid) -> String {
    format!("{ROUTE_PREFIX}/jobs/{job_id}/progress")
}

/// `/api/local-ai/jobs/{id}/fail`.
pub fn fail_path(job_id: Uuid) -> String {
    format!("{ROUTE_PREFIX}/jobs/{job_id}/fail")
}

/// `/api/local-ai/jobs/{id}/references/{position}` (spec 129).
pub fn reference_path(job_id: Uuid, position: u32) -> String {
    format!("{ROUTE_PREFIX}/jobs/{job_id}/references/{position}")
}

/// The one capability the server acts on today.
pub const CAPABILITY_IMAGE_GENERATION: &str = "image_generation";
/// A claimed job's kind.
pub const KIND_IMAGE_GENERATION: &str = "image_generation";

/// The header the worker reports the seed it used in, on the upload.
pub const SEED_USED_HEADER: &str = "x-seed-used";

/// The prefix every worker key starts with.
pub const KEY_PREFIX: &str = "tfai_";

/// What a worker's progress beat may say it is doing.
pub const STAGES: &[&str] = &["queued_locally", "sampling", "uploading"];

/// Codes the fail route takes; anything else is stored as `other`.
pub const FAIL_CODES: &[&str] = &[
    "generator_unreachable",
    "workflow_refused",
    "out_of_memory",
    "bad_output",
    "cancelled",
    "timeout",
    REFERENCE_UNAVAILABLE,
    "other",
];

/// Spec 129: a job's reference picture could not be had, so nothing was
/// painted.
pub const REFERENCE_UNAVAILABLE: &str = "reference_unavailable";

/// The longest fail message kept.
pub const FAIL_MESSAGE_MAX_CHARS: usize = 200;

/// Most jobs at once one key may run.
pub const MAX_CAPACITY: u8 = 4;

/// Spec 116: what a model does with a "leave out" (negative) description.
/// Not knowing is `None`, never a third value here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NegativePromptSupport {
    /// The model uses it (Qwen-Image).
    Honoured,
    /// The model has no pass for it (FLUX.1 [schnell] at guidance 1.0).
    Ignored,
}

impl NegativePromptSupport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Honoured => "honoured",
            Self::Ignored => "ignored",
        }
    }

    /// `honoured` or `ignored`, any case, trimmed; anything else is `None`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "honoured" => Some(Self::Honoured),
            "ignored" => Some(Self::Ignored),
            _ => None,
        }
    }
}

/// Spec 129: whether a generator can paint from reference pictures. Not
/// saying is `None`, which the server treats as no.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReferenceSupport {
    Supported,
    Unsupported,
}

impl ReferenceSupport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Unsupported => "unsupported",
        }
    }

    /// `supported` or `unsupported`, any case, trimmed; anything else is
    /// `None`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "supported" => Some(Self::Supported),
            "unsupported" => Some(Self::Unsupported),
            _ => None,
        }
    }
}

/// A value the server does not recognise reads as "not said", so a newer
/// worker never fails an older server's hello, nor the reverse.
fn lenient_support<'de, D>(de: D) -> Result<Option<NegativePromptSupport>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = serde_json::Value::deserialize(de)?;
    Ok(raw.as_str().and_then(NegativePromptSupport::parse))
}

/// As [`lenient_support`], for [`ReferenceSupport`].
fn lenient_references<'de, D>(de: D) -> Result<Option<ReferenceSupport>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = serde_json::Value::deserialize(de)?;
    Ok(raw.as_str().and_then(ReferenceSupport::parse))
}

/// `POST /hello`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub version: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub model_label: String,
    #[serde(default)]
    pub workflow_fingerprint: Option<String>,
    #[serde(default = "one")]
    pub capacity: u8,
    /// Spec 116. Absent: the worker does not know (or predates it).
    #[serde(
        default,
        deserialize_with = "lenient_support",
        skip_serializing_if = "Option::is_none"
    )]
    pub negative_prompt: Option<NegativePromptSupport>,
    /// Spec 129. Absent: the worker predates references, so it has none.
    #[serde(
        default,
        deserialize_with = "lenient_references",
        skip_serializing_if = "Option::is_none"
    )]
    pub references: Option<ReferenceSupport>,
}

fn one() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloAnswer {
    pub heartbeat_seconds: u64,
    pub claim_wait_seconds: u64,
    pub key_name: String,
}

/// `POST /claim`'s answer when a job arrived.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimAnswer {
    pub job: ClaimedJob,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedJob {
    pub kind: String,
    pub id: Uuid,
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub seed: Option<u64>,
    pub deadline: DateTime<Utc>,
    pub upload: UploadTicket,
    /// Spec 129: the pictures to paint from, in the order the prompt names
    /// them ("image 1" is the first). Absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<ClaimedReference>,
}

/// One reference picture of a claimed job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimedReference {
    /// From 1.
    pub position: u32,
    /// [`reference_path`], fetched with the worker's key.
    pub path: String,
}

/// Where the picture goes: spec 111's ticket route. `url` is absolute or
/// relative to the server's origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadTicket {
    pub url: String,
    pub expires_at: DateTime<Utc>,
    /// The most bytes the upload may be.
    pub max_bytes: u64,
}

/// `POST /jobs/{id}/progress`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub stage: String,
    #[serde(default)]
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressAnswer {
    pub cancel: bool,
}

/// `POST /jobs/{id}/fail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fail {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

/// Every refusal's body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

/// Refusal codes.
pub const FEATURE_OFF: &str = "FEATURE_OFF";
pub const KEY_UNKNOWN: &str = "KEY_UNKNOWN";
pub const TOO_MANY_CLAIMS: &str = "TOO_MANY_CLAIMS";
pub const JOB_UNKNOWN: &str = "JOB_UNKNOWN";
pub const JOB_ENDED: &str = "JOB_ENDED";

/// A fail code as the server stores it.
pub fn bounded_fail_code(code: &str) -> &'static str {
    FAIL_CODES
        .iter()
        .find(|c| **c == code)
        .copied()
        .unwrap_or("other")
}

/// A fail message cut to [`FAIL_MESSAGE_MAX_CHARS`].
pub fn bounded_fail_message(message: &str) -> String {
    message.chars().take(FAIL_MESSAGE_MAX_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_reads_camel_case_and_defaults_capacity() {
        let hello: Hello = serde_json::from_str(
            r#"{"version":"0.1.0","modelLabel":"FLUX.1 [schnell] fp8","capabilities":["image_generation","later"]}"#,
        )
        .unwrap();
        assert_eq!(hello.capacity, 1);
        assert_eq!(hello.workflow_fingerprint, None);
        assert_eq!(hello.capabilities.len(), 2);
    }

    #[test]
    fn a_hello_without_the_capability_is_unknown() {
        let hello: Hello =
            serde_json::from_str(r#"{"version":"0.1.0","modelLabel":"FLUX.1 [schnell] fp8"}"#)
                .unwrap();
        assert_eq!(hello.negative_prompt, None);
    }

    #[test]
    fn a_hello_carries_the_capability_and_omits_it_when_unknown() {
        let hello: Hello = serde_json::from_str(
            r#"{"version":"0.2.0","modelLabel":"Qwen-Image fp8","negativePrompt":"honoured"}"#,
        )
        .unwrap();
        assert_eq!(hello.negative_prompt, Some(NegativePromptSupport::Honoured));
        let sent = serde_json::to_value(&hello).unwrap();
        assert_eq!(sent["negativePrompt"], "honoured");
        let unknown = Hello {
            negative_prompt: None,
            ..hello
        };
        let sent = serde_json::to_value(&unknown).unwrap();
        assert!(sent.get("negativePrompt").is_none(), "{sent}");
    }

    #[test]
    fn an_unrecognised_capability_reads_as_unknown_rather_than_refusing() {
        let hello: Hello = serde_json::from_str(
            r#"{"version":"9.0.0","modelLabel":"x","negativePrompt":"sometimes"}"#,
        )
        .unwrap();
        assert_eq!(hello.negative_prompt, None);
        let hello: Hello =
            serde_json::from_str(r#"{"version":"9.0.0","modelLabel":"x","negativePrompt":7}"#)
                .unwrap();
        assert_eq!(hello.negative_prompt, None);
    }

    #[test]
    fn negative_prompt_support_parses_its_two_words_only() {
        assert_eq!(
            NegativePromptSupport::parse("honoured"),
            Some(NegativePromptSupport::Honoured)
        );
        assert_eq!(
            NegativePromptSupport::parse(" Ignored "),
            Some(NegativePromptSupport::Ignored)
        );
        assert_eq!(NegativePromptSupport::parse(""), None);
        assert_eq!(NegativePromptSupport::parse("maybe"), None);
        assert_eq!(NegativePromptSupport::Ignored.as_str(), "ignored");
    }

    #[test]
    fn a_hello_carries_references_and_silence_or_nonsense_is_not_said() {
        let read = |extra: &str| -> Hello {
            serde_json::from_str(&format!(
                r#"{{"version":"0.3.0","modelLabel":"FLUX.2 [klein] 4B"{extra}}}"#
            ))
            .unwrap()
        };
        let yes = read(r#","references":"supported""#);
        assert_eq!(yes.references, Some(ReferenceSupport::Supported));
        assert_eq!(
            serde_json::to_value(&yes).unwrap()["references"],
            "supported"
        );
        let no = read(r#","references":"unsupported""#);
        assert_eq!(no.references, Some(ReferenceSupport::Unsupported));
        let silent = read("");
        assert_eq!(silent.references, None);
        let sent = serde_json::to_value(&silent).unwrap();
        assert!(sent.get("references").is_none(), "{sent}");
        assert_eq!(read(r#","references":"some""#).references, None);
        assert_eq!(read(r#","references":4"#).references, None);
    }

    #[test]
    fn a_claim_reads_with_and_without_references() {
        let id = Uuid::nil();
        let mut claim = serde_json::json!({
            "kind": KIND_IMAGE_GENERATION, "id": id, "prompt": "a stag",
            "width": 832, "height": 1216, "deadline": "2099-01-01T00:00:00Z",
            "upload": {"url": "/u", "expiresAt": "2099-01-01T00:00:00Z", "maxBytes": 10}
        });
        let plain: ClaimedJob = serde_json::from_value(claim.clone()).unwrap();
        assert!(plain.references.is_empty());
        let sent = serde_json::to_value(&plain).unwrap();
        assert!(sent.get("references").is_none(), "{sent}");

        claim["references"] = serde_json::json!([
            {"position": 1, "path": reference_path(id, 1)},
            {"position": 2, "path": reference_path(id, 2)},
        ]);
        let with: ClaimedJob = serde_json::from_value(claim).unwrap();
        let positions: Vec<u32> = with.references.iter().map(|r| r.position).collect();
        assert_eq!(positions, [1, 2]);
        assert_eq!(
            with.references[1].path,
            "/api/local-ai/jobs/00000000-0000-0000-0000-000000000000/references/2"
        );
    }

    #[test]
    fn an_unknown_fail_code_is_other_and_long_messages_are_cut() {
        assert_eq!(bounded_fail_code("out_of_memory"), "out_of_memory");
        assert_eq!(
            bounded_fail_code("reference_unavailable"),
            REFERENCE_UNAVAILABLE
        );
        assert_eq!(bounded_fail_code("rm -rf"), "other");
        assert_eq!(bounded_fail_message(&"x".repeat(500)).len(), 200);
    }

    #[test]
    fn job_paths() {
        let id = Uuid::nil();
        assert_eq!(
            progress_path(id),
            "/api/local-ai/jobs/00000000-0000-0000-0000-000000000000/progress"
        );
        assert!(fail_path(id).ends_with("/fail"));
    }
}
