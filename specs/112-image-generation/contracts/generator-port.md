# Contract: The Image-Generation Port and the ComfyUI Adapter

**Feature**: [../spec.md](../spec.md) | **Research**: [../research.md](../research.md) R3-R5

Lives in `crates/thunderforge-imagegen` (no ThunderForge types; proposed
upstream as `mbr-imagegen`).

## The port

```rust
pub struct GeneratorInfo { pub adapter: &'static str, pub model_label: String, pub workflow_fingerprint: Option<String> }

pub struct GenerateRequest {
    pub prompt: String,
    pub negative_prompt: String,
    pub width: u32,
    pub height: u32,
    pub seed: Option<u64>,
    /// Caller's id for the run (ComfyUI client_id); opaque to the adapter.
    pub run_label: String,
    /// Bytes the adapter may read from the generator before giving up.
    pub max_bytes: u64,
}

pub struct GeneratedImage { pub bytes: bytes::Bytes, pub content_type: String, pub seed_used: Option<u64>, pub remote_run_id: Option<String> }

#[non_exhaustive]
pub enum GenerateError {
    Unreachable,               // connect/DNS/TLS failure, 5xx on health
    Busy,                      // generator says it is at capacity
    Refused(String),           // workflow/node errors, validation
    Timeout,                   // caller's deadline (the adapter also cancels)
    Cancelled,
    BadOutput(String),         // no image, too large, wrong type
    Protocol(String),          // unexpected response shape
}
impl GenerateError { pub fn code(&self) -> &'static str; pub fn is_generator_fault(&self) -> bool; }

#[async_trait::async_trait]
pub trait ImageGenerator: Send + Sync {
    fn describe(&self) -> GeneratorInfo;
    async fn health(&self) -> Result<(), GenerateError>;
    async fn generate(&self, req: GenerateRequest, cancel: CancellationToken) -> Result<GeneratedImage, GenerateError>;
}
```

Rules every adapter keeps (a conformance test runs against `mem` and the
fake ComfyUI):

- `generate` returns `Cancelled` promptly after `cancel` fires, having asked
  the generator to stop that run only.
- Errors never carry the endpoint, the token or the prompt in their message.
- `bytes.len() <= max_bytes`, enforced while streaming.

## ComfyUI adapter

Configuration: `endpoint` (http or https base URL), optional bearer token,
workflow JSON (API format), optional output node id.

| Step | Request | Success | Failure mapping |
|---|---|---|---|
| health | `GET /system_stats` (2 s) | 200 | `Unreachable` |
| submit | `POST /prompt` `{"prompt": <workflow with values>, "client_id": run_label}` | `{"prompt_id": "...", "number": n}` | 400 with `node_errors` → `Refused`; connect error → `Unreachable`; other 5xx → `Protocol` |
| wait | `GET /history/{prompt_id}` every 1 s, backing off to 3 s | entry with `outputs[<node>].images[0]` | `status.status_str == "error"` → `Refused(message)` |
| fetch | `GET /view?filename=&subfolder=&type=output` | image bytes | non-image / oversize → `BadOutput` |
| cancel (queued) | `POST /queue` `{"delete": [prompt_id]}` | | ignored |
| cancel (running) | `GET /queue`; only if `queue_running` holds `prompt_id`: `POST /interrupt` | | ignored |

### Workflow placeholders

Whole JSON string values, replaced by typed values in the parsed tree:

| Placeholder | Replaced with |
|---|---|
| `"$prompt"` (required) | string |
| `"$negative_prompt"` | string (empty if none) |
| `"$seed"` | integer (random u32 when none requested; reported as `seed_used`) |
| `"$width"`, `"$height"` | integers |

Load-time refusals (shown in admin settings): not JSON; not API format (no
`class_type` nodes); no `$prompt`; zero or several `SaveImage` nodes and no
`output_node` set. Fingerprint: SHA-256 of the file bytes.

## OpenAI-compatible adapter (later; checked against the port now)

`POST {endpoint}/v1/images/generations` `{model, prompt, size: "WxH", n: 1,
response_format: "b64_json"}`; `health` = `GET {endpoint}/v1/models`.
Negative prompt and seed are dropped when unsupported; `seed_used = None`.
Cancel drops the request future.
