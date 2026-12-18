//! The ComfyUI adapter (contracts/worker-protocol.md §3): ComfyUI's own HTTP
//! API on the same machine.
//!
//! | Step | Request |
//! |---|---|
//! | health | `GET /system_stats` (2 s) |
//! | submit | `POST /prompt {prompt, client_id}` |
//! | wait | `GET /history/{prompt_id}`, every second backing off to three |
//! | fetch | `GET /view?filename=&subfolder=&type=` |
//! | cancel, queued | `POST /queue {"delete": [prompt_id]}` |
//! | cancel, running | `POST /interrupt`, only if `GET /queue` shows this prompt running |
//!
//! Cancelling never interrupts the person's own other work in the same
//! ComfyUI. Errors carry no address and no description.

use std::time::Duration;

use bytes::{Bytes, BytesMut};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::workflow::{Fill, Workflow};
use crate::{GenerateError, GenerateRequest, GeneratedImage, GeneratorInfo, ImageGenerator};

pub struct ComfyUi {
    base: Url,
    workflow: Workflow,
    model_label: String,
    negative_prompt: Option<crate::protocol::NegativePromptSupport>,
    http: reqwest::Client,
    poll_min: Duration,
    poll_max: Duration,
}

impl ComfyUi {
    pub fn new(base: Url, workflow: Workflow, model_label: impl Into<String>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
            .build()
            .expect("an HTTP client builds");
        Self {
            base,
            negative_prompt: workflow.negative_prompt(),
            workflow,
            model_label: model_label.into(),
            http,
            poll_min: Duration::from_secs(1),
            poll_max: Duration::from_secs(3),
        }
    }

    /// How often history is read while a run is in progress.
    pub fn with_poll(mut self, min: Duration, max: Duration) -> Self {
        self.poll_min = min;
        self.poll_max = max;
        self
    }

    fn url(&self, path: &str) -> Result<Url, GenerateError> {
        self.base
            .join(path)
            .map_err(|_| GenerateError::Protocol("bad ComfyUI address".into()))
    }

    async fn submit(&self, req: &GenerateRequest, seed: u64) -> Result<String, GenerateError> {
        let prompt = self.workflow.fill(&Fill {
            prompt: &req.prompt,
            negative_prompt: &req.negative_prompt,
            seed,
            width: req.width,
            height: req.height,
        });
        let response = self
            .http
            .post(self.url("prompt")?)
            .json(&json!({ "prompt": prompt, "client_id": req.run_label }))
            .send()
            .await
            .map_err(transport)?;
        let status = response.status();
        let body: Value = response.json().await.map_err(|_| {
            GenerateError::Protocol("ComfyUI's answer to a prompt was not JSON".into())
        })?;
        let node_errors = body
            .get("node_errors")
            .and_then(Value::as_object)
            .is_some_and(|m| !m.is_empty());
        if !status.is_success() || node_errors {
            return Err(GenerateError::Refused(refusal_reason(&body)));
        }
        body.get("prompt_id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| GenerateError::Protocol("ComfyUI gave no prompt id".into()))
    }

    /// Reads history until the prompt's output has an image.
    async fn wait(
        &self,
        prompt_id: &str,
        cancel: &CancellationToken,
    ) -> Result<(String, String, String), GenerateError> {
        let mut pause = self.poll_min;
        loop {
            tokio::select! {
                () = cancel.cancelled() => return Err(GenerateError::Cancelled),
                () = tokio::time::sleep(pause) => {}
            }
            pause = (pause + pause / 2).min(self.poll_max);
            let history: Value = self
                .http
                .get(self.url(&format!("history/{prompt_id}"))?)
                .send()
                .await
                .map_err(transport)?
                .json()
                .await
                .map_err(|_| GenerateError::Protocol("ComfyUI's history was not JSON".into()))?;
            let Some(run) = history.get(prompt_id) else {
                continue;
            };
            let status = run.get("status");
            if status
                .and_then(|s| s.get("status_str"))
                .and_then(Value::as_str)
                == Some("error")
            {
                let message = execution_error(status.unwrap_or(&Value::Null));
                return Err(if is_out_of_memory(&message) {
                    GenerateError::OutOfMemory
                } else {
                    GenerateError::Refused(message)
                });
            }
            let image = run
                .get("outputs")
                .and_then(|o| o.get(self.workflow.output_node()))
                .and_then(|n| n.get("images"))
                .and_then(|i| i.get(0));
            if let Some(image) = image {
                let field = |name: &str| {
                    image
                        .get(name)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                let kind = Some(field("type"))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| "output".into());
                return Ok((field("filename"), field("subfolder"), kind));
            }
            let completed = status
                .and_then(|s| s.get("completed"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if completed {
                return Err(GenerateError::BadOutput(
                    "the workflow produced no image".into(),
                ));
            }
        }
    }

    async fn fetch(
        &self,
        (filename, subfolder, kind): (String, String, String),
        max_bytes: u64,
    ) -> Result<(Bytes, String), GenerateError> {
        let mut url = self.url("view")?;
        url.query_pairs_mut()
            .append_pair("filename", &filename)
            .append_pair("subfolder", &subfolder)
            .append_pair("type", &kind);
        let mut response = self.http.get(url).send().await.map_err(transport)?;
        if !response.status().is_success() {
            return Err(GenerateError::BadOutput(format!(
                "ComfyUI answered {} for the picture",
                response.status()
            )));
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !content_type.starts_with("image/") {
            return Err(GenerateError::BadOutput(
                "ComfyUI's answer is not an image".into(),
            ));
        }
        let mut bytes = BytesMut::new();
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            if (bytes.len() + chunk.len()) as u64 > max_bytes {
                return Err(GenerateError::BadOutput("the picture is too large".into()));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((bytes.freeze(), content_type))
    }

    /// Stops only this prompt: out of the queue if it waits there,
    /// interrupted only if it is the one running.
    async fn cancel_prompt(&self, prompt_id: &str) {
        let Ok(queue_url) = self.url("queue") else {
            return;
        };
        let queue: Option<Value> = match self.http.get(queue_url.clone()).send().await {
            Ok(r) => r.json().await.ok(),
            Err(_) => None,
        };
        let holds = |list: &str| {
            queue
                .as_ref()
                .and_then(|q| q.get(list))
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|item| item.get(1).and_then(Value::as_str) == Some(prompt_id))
                })
        };
        if holds("queue_running") {
            if let Ok(url) = self.url("interrupt") {
                let _ = self.http.post(url).json(&json!({})).send().await;
            }
        } else {
            let _ = self
                .http
                .post(queue_url)
                .json(&json!({ "delete": [prompt_id] }))
                .send()
                .await;
        }
    }
}

fn transport(e: reqwest::Error) -> GenerateError {
    if e.is_timeout() {
        GenerateError::Timeout
    } else if e.is_connect() {
        GenerateError::Unreachable
    } else {
        GenerateError::Protocol("the connection to ComfyUI failed".into())
    }
}

fn is_out_of_memory(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("out of memory") || lower.contains("outofmemory")
}

/// A short reason from a refused prompt's answer.
fn refusal_reason(body: &Value) -> String {
    let message = body
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("ComfyUI refused the workflow");
    let nodes: Vec<String> = body
        .get("node_errors")
        .and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    let reason = if nodes.is_empty() {
        message.to_owned()
    } else {
        format!("{message} (nodes {})", nodes.join(", "))
    };
    crate::protocol::bounded_fail_message(&reason)
}

/// The exception message of an errored run.
fn execution_error(status: &Value) -> String {
    let message = status
        .get("messages")
        .and_then(Value::as_array)
        .and_then(|messages| {
            messages.iter().find_map(|m| {
                (m.get(0).and_then(Value::as_str) == Some("execution_error"))
                    .then(|| m.get(1)?.get("exception_message")?.as_str())
                    .flatten()
            })
        })
        .unwrap_or("the workflow failed");
    crate::protocol::bounded_fail_message(message.trim())
}

impl ComfyUi {
    /// Overrides what the workflow states about "leave out" descriptions
    /// (spec 116: the worker's `--negative-prompt`). `None` keeps the
    /// workflow's statement.
    pub fn with_negative_prompt(
        mut self,
        support: Option<crate::protocol::NegativePromptSupport>,
    ) -> Self {
        if support.is_some() {
            self.negative_prompt = support;
        }
        self
    }
}

#[async_trait::async_trait]
impl ImageGenerator for ComfyUi {
    fn describe(&self) -> GeneratorInfo {
        GeneratorInfo {
            adapter: "comfyui",
            model_label: self.model_label.clone(),
            workflow_fingerprint: Some(self.workflow.fingerprint().to_owned()),
            negative_prompt: self.negative_prompt,
        }
    }

    async fn health(&self) -> Result<(), GenerateError> {
        let response = self
            .http
            .get(self.url("system_stats")?)
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .map_err(|_| GenerateError::Unreachable)?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(GenerateError::Unreachable)
        }
    }

    async fn generate(
        &self,
        req: GenerateRequest,
        cancel: CancellationToken,
    ) -> Result<GeneratedImage, GenerateError> {
        if cancel.is_cancelled() {
            return Err(GenerateError::Cancelled);
        }
        let seed = req.seed.unwrap_or_else(crate::random_seed);
        let prompt_id = self.submit(&req, seed).await?;
        let output = match self.wait(&prompt_id, &cancel).await {
            Ok(output) => output,
            Err(GenerateError::Cancelled) => {
                self.cancel_prompt(&prompt_id).await;
                return Err(GenerateError::Cancelled);
            }
            Err(e) => return Err(e),
        };
        let (bytes, content_type) = self.fetch(output, req.max_bytes).await?;
        Ok(GeneratedImage {
            bytes,
            content_type,
            seed_used: Some(seed),
        })
    }
}

#[cfg(test)]
#[path = "comfyui_tests.rs"]
mod tests;
