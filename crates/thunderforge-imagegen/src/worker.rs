//! The worker loop: a person's machine, connected out to their ThunderForge
//! server (contracts/worker-protocol.md).
//!
//! `hello` → `claim` (a long poll) → fetch the job's reference pictures, if it
//! has any → generate, with a progress beat every few seconds, cancelling when
//! a beat's answer says so → `PUT` the picture to the job's upload ticket, or
//! `fail` with a bounded code → claim again.
//!
//! A job whose references cannot all be fetched fails with
//! `reference_unavailable`: it is never painted without them (spec 129).
//!
//! - `401` (the key was revoked or never existed): stop, and say so.
//! - `503 FEATURE_OFF`: idle, and say hello again a minute later.
//! - A network error: back off from one second doubling to thirty, and say
//!   once per streak that it is retrying.
//!
//! The description is never logged unless the person asks (`log_prompts`).
//! Nothing here sends telemetry: the server counts every outcome it is told.

use std::time::Duration;

use bytes::{Bytes, BytesMut};
use mbr_imagegen::{
    DynImageGenerator, GenerateError, GenerateRequest, GeneratedImage, ImageGenerator,
};
use reqwest::StatusCode;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::protocol::{
    self, ClaimAnswer, ClaimedJob, ClaimedReference, Fail, Hello, HelloAnswer,
    NegativePromptSupport, Progress, ProgressAnswer, ReferenceSupport, Refusal,
};

/// The most bytes one reference picture may be. The server sends PNGs of at
/// most 1344 pixels a side, which cannot reach this.
const MAX_REFERENCE_BYTES: usize = 16 << 20;

/// What the loop needs to know. Its `Debug` never shows the key.
#[derive(Clone)]
pub struct WorkerConfig {
    /// The instance's public URL.
    pub server: Url,
    /// The worker key (`tfai_…`).
    pub key: String,
    /// Reported in `hello`.
    pub version: String,
    /// Jobs at once (the server caps it at 4).
    pub capacity: u8,
    /// Reported in `hello`: what the model does with a "leave out"
    /// description (spec 116). `None`: nobody said.
    pub negative_prompt: Option<NegativePromptSupport>,
    /// Reported in `hello`: whether the generator can paint from reference
    /// pictures (spec 129). `None`: nobody said, which the server takes as no.
    pub references: Option<ReferenceSupport>,
    /// Log each job's description (off by default).
    pub log_prompts: bool,
    /// How long to idle while the server has image generation switched off.
    pub feature_off_retry: Duration,
    /// The first and the longest wait after a network error.
    pub backoff_min: Duration,
    pub backoff_max: Duration,
}

impl std::fmt::Debug for WorkerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerConfig")
            .field("server", &self.server.as_str())
            .field("key", &"[redacted]")
            .field("version", &self.version)
            .field("capacity", &self.capacity)
            .field("negative_prompt", &self.negative_prompt)
            .field("references", &self.references)
            .field("log_prompts", &self.log_prompts)
            .finish_non_exhaustive()
    }
}

impl WorkerConfig {
    pub fn new(server: Url, key: impl Into<String>) -> Self {
        Self {
            server,
            key: key.into(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            capacity: 1,
            negative_prompt: None,
            references: None,
            log_prompts: false,
            feature_off_retry: Duration::from_secs(60),
            backoff_min: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
        }
    }
}

/// Why the loop ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    /// The server does not know the key: it was revoked, or mistyped.
    KeyRefused,
    /// Asked to stop.
    Shutdown,
}

/// What a route call came to, beyond its answer.
#[derive(Debug)]
enum CallError {
    KeyRefused,
    FeatureOff,
    TooManyClaims,
    /// Any other refusal, with its status and code.
    Refused(StatusCode, String),
    Network(String),
}

#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    server: Url,
    key: String,
}

impl Client {
    fn new(config: &WorkerConfig, claim_wait: Duration) -> Self {
        let http = reqwest::Client::builder()
            .timeout(claim_wait + Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(concat!("thunderforge-local-ai/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("an HTTP client builds");
        Self {
            http,
            server: config.server.clone(),
            key: config.key.clone(),
        }
    }

    fn url(&self, path: &str) -> Result<Url, CallError> {
        self.server
            .join(path)
            .map_err(|e| CallError::Network(format!("bad server address: {e}")))
    }

    async fn post<B: serde::Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<reqwest::Response, CallError> {
        let response = self
            .http
            .post(self.url(path)?)
            .bearer_auth(&self.key)
            .json(body)
            .send()
            .await
            .map_err(|e| CallError::Network(network_reason(&e)))?;
        refusal(response).await
    }

    /// One reference picture. The key goes only to the server this worker is
    /// connected to, whatever address the claim carried.
    async fn reference(&self, reference: &ClaimedReference) -> Result<Bytes, String> {
        let url = self
            .url(&reference.path)
            .map_err(|_| "bad address".to_owned())?;
        if url.origin() != self.server.origin() {
            return Err("its address is not on the server".to_owned());
        }
        let mut response = self
            .http
            .get(url)
            .bearer_auth(&self.key)
            .send()
            .await
            .map_err(|e| network_reason(&e))?;
        if !response.status().is_success() {
            return Err(format!("the server answered {}", response.status()));
        }
        let mut picture = BytesMut::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| network_reason(&e))? {
            if picture.len() + chunk.len() > MAX_REFERENCE_BYTES {
                return Err("it is too large".to_owned());
            }
            picture.extend_from_slice(&chunk);
        }
        if picture.is_empty() {
            return Err("it is empty".to_owned());
        }
        Ok(picture.freeze())
    }
}

/// A transport error in words that carry no address.
fn network_reason(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "timed out".to_owned()
    } else if e.is_connect() {
        "could not connect".to_owned()
    } else {
        "the connection failed".to_owned()
    }
}

/// Passes a success through; turns a refusal into a [`CallError`].
async fn refusal(response: reqwest::Response) -> Result<reqwest::Response, CallError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let code = response
        .json::<Refusal>()
        .await
        .map(|r| r.code)
        .unwrap_or_default();
    Err(match status {
        StatusCode::UNAUTHORIZED => CallError::KeyRefused,
        StatusCode::SERVICE_UNAVAILABLE if code == protocol::FEATURE_OFF => CallError::FeatureOff,
        StatusCode::TOO_MANY_REQUESTS => CallError::TooManyClaims,
        s if s.is_server_error() => CallError::Network(format!("the server answered {s}")),
        s => CallError::Refused(s, code),
    })
}

/// Says hello: what this worker runs. The answer names the key.
async fn hello(
    client: &Client,
    config: &WorkerConfig,
    generator: &DynImageGenerator,
) -> Result<HelloAnswer, CallError> {
    let info = generator.describe();
    let body = Hello {
        version: config.version.clone(),
        capabilities: vec![protocol::CAPABILITY_IMAGE_GENERATION.to_owned()],
        model_label: info.model_label,
        workflow_fingerprint: info.workflow_fingerprint,
        capacity: config.capacity.clamp(1, protocol::MAX_CAPACITY),
        negative_prompt: config.negative_prompt,
        references: config.references,
    };
    client
        .post(protocol::HELLO, &body)
        .await?
        .json::<HelloAnswer>()
        .await
        .map_err(|_| CallError::Network("the server's hello answer was not understood".into()))
}

/// Checks a worker can start: the generator answers, and the server knows
/// the key. The `check` command.
pub async fn check(
    config: &WorkerConfig,
    generator: &DynImageGenerator,
) -> Result<HelloAnswer, String> {
    generator
        .health()
        .await
        .map_err(|e| format!("image generator: {e}"))?;
    let client = Client::new(config, Duration::from_secs(5));
    hello(&client, config, generator)
        .await
        .map_err(|e| match e {
            CallError::KeyRefused => {
                "the server does not know this key (revoked or mistyped)".into()
            }
            CallError::FeatureOff => {
                "the server has image generation switched off; an administrator can switch it on"
                    .into()
            }
            CallError::TooManyClaims => "the server is busy with this key".into(),
            CallError::Refused(status, code) => format!("the server refused: {status} {code}"),
            CallError::Network(reason) => format!("the server: {reason}"),
        })
}

/// Runs until the key is refused or `shutdown` is cancelled.
pub async fn run(
    config: WorkerConfig,
    generator: DynImageGenerator,
    shutdown: CancellationToken,
) -> Stopped {
    let mut backoff = Backoff::new(config.backoff_min, config.backoff_max);
    let mut jobs: JoinSet<()> = JoinSet::new();
    let capacity = usize::from(config.capacity.clamp(1, protocol::MAX_CAPACITY));
    let hello_client = Client::new(&config, Duration::from_secs(5));
    'connect: loop {
        if shutdown.is_cancelled() {
            break Stopped::Shutdown;
        }
        let answer = match hello(&hello_client, &config, &generator).await {
            Ok(answer) => answer,
            Err(CallError::KeyRefused) => {
                tracing::error!(
                    "the server refused this worker key: it was revoked or is mistyped"
                );
                break Stopped::KeyRefused;
            }
            Err(CallError::FeatureOff) => {
                tracing::info!("image generation is switched off on the server; waiting");
                if sleep_or_stop(config.feature_off_retry, &shutdown).await {
                    break Stopped::Shutdown;
                }
                continue;
            }
            Err(e) => {
                backoff.note(&e);
                if sleep_or_stop(backoff.next(), &shutdown).await {
                    break Stopped::Shutdown;
                }
                continue;
            }
        };
        backoff.reset();
        tracing::info!(
            key = %answer.key_name,
            model = %generator.describe().model_label,
            "connected as {} ({})",
            answer.key_name,
            generator.describe().model_label
        );
        let heartbeat = Duration::from_secs(answer.heartbeat_seconds.max(1));
        let client = Client::new(&config, Duration::from_secs(answer.claim_wait_seconds));

        loop {
            while jobs.try_join_next().is_some() {}
            if jobs.len() >= capacity {
                tokio::select! {
                    _ = jobs.join_next() => {}
                    () = shutdown.cancelled() => break 'connect Stopped::Shutdown,
                }
                continue;
            }
            if shutdown.is_cancelled() {
                break 'connect Stopped::Shutdown;
            }
            // The claim is awaited whole: dropping it midway could leave a job
            // the server handed out with nobody running it.
            match claim(&client).await {
                Ok(Some(job)) => {
                    backoff.reset();
                    let run = JobRun {
                        client: client.clone(),
                        generator: generator.clone(),
                        heartbeat,
                        log_prompts: config.log_prompts,
                        cancel: shutdown.child_token(),
                    };
                    jobs.spawn(run.run(job));
                }
                Ok(None) => backoff.reset(),
                Err(CallError::KeyRefused) => {
                    tracing::error!("the server refused this worker key: it was revoked");
                    jobs.shutdown().await;
                    break 'connect Stopped::KeyRefused;
                }
                Err(CallError::FeatureOff) => {
                    tracing::info!("image generation was switched off on the server; waiting");
                    if sleep_or_stop(config.feature_off_retry, &shutdown).await {
                        break 'connect Stopped::Shutdown;
                    }
                    continue 'connect;
                }
                Err(CallError::TooManyClaims) => {
                    if sleep_or_stop(Duration::from_secs(1), &shutdown).await {
                        break 'connect Stopped::Shutdown;
                    }
                }
                Err(e) => {
                    backoff.note(&e);
                    if sleep_or_stop(backoff.next(), &shutdown).await {
                        break 'connect Stopped::Shutdown;
                    }
                    continue 'connect;
                }
            }
        }
    }
}

/// Sleeps, or answers true at once if asked to stop.
async fn sleep_or_stop(wait: Duration, shutdown: &CancellationToken) -> bool {
    tokio::select! {
        () = tokio::time::sleep(wait) => false,
        () = shutdown.cancelled() => true,
    }
}

async fn claim(client: &Client) -> Result<Option<ClaimedJob>, CallError> {
    let response = client.post(protocol::CLAIM, &serde_json::json!({})).await?;
    if response.status() == StatusCode::NO_CONTENT {
        return Ok(None);
    }
    let answer = response
        .json::<ClaimAnswer>()
        .await
        .map_err(|_| CallError::Network("the server's claim answer was not understood".into()))?;
    if answer.job.kind != protocol::KIND_IMAGE_GENERATION {
        tracing::warn!(kind = %answer.job.kind, "a job of a kind this worker does not run");
    }
    Ok(Some(answer.job))
}

/// Why a job made no picture.
#[derive(Debug)]
enum JobError {
    Generator(GenerateError),
    /// Which reference (from 1) could not be had, and why.
    Reference(u32, String),
}

impl JobError {
    fn code(&self) -> &'static str {
        match self {
            Self::Generator(e) => e.code(),
            Self::Reference(..) => protocol::REFERENCE_UNAVAILABLE,
        }
    }
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Generator(e) => e.fmt(f),
            Self::Reference(position, why) => {
                write!(
                    f,
                    "reference picture {position} could not be fetched: {why}"
                )
            }
        }
    }
}

/// One job, from claim to upload or failure.
struct JobRun {
    client: Client,
    generator: DynImageGenerator,
    heartbeat: Duration,
    log_prompts: bool,
    cancel: CancellationToken,
}

impl JobRun {
    async fn run(self, job: ClaimedJob) {
        let id = job.id;
        if self.log_prompts {
            tracing::info!(job = %id, prompt = %job.prompt, "generating");
        } else {
            tracing::info!(job = %id, "generating");
        }
        let generating = self.make(&job);
        tokio::pin!(generating);
        let mut beat = tokio::time::interval(self.heartbeat);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut told_to_stop = false;
        let outcome = loop {
            tokio::select! {
                outcome = &mut generating => break outcome,
                _ = beat.tick() => {
                    if self.beat(id, "sampling").await {
                        told_to_stop = true;
                        self.cancel.cancel();
                    }
                }
            }
        };
        match outcome {
            Ok(image) => {
                self.beat(id, "uploading").await;
                match self.upload(&job, image).await {
                    Ok(()) => tracing::info!(job = %id, "finished"),
                    Err(reason) => tracing::warn!(job = %id, "upload refused: {reason}"),
                }
            }
            Err(JobError::Generator(GenerateError::Cancelled)) if told_to_stop => {
                tracing::info!(job = %id, "cancelled by the server");
            }
            Err(e) => {
                tracing::warn!(job = %id, code = e.code(), "failed: {e}");
                let fail = Fail {
                    code: e.code().to_owned(),
                    message: protocol::bounded_fail_message(&e.to_string()),
                };
                if let Err(e) = self.client.post(&protocol::fail_path(id), &fail).await {
                    tracing::warn!(job = %id, "could not report the failure: {e:?}");
                }
            }
        }
    }

    /// Fetches every reference, then paints. One reference missing and
    /// nothing is painted.
    async fn make(&self, job: &ClaimedJob) -> Result<GeneratedImage, JobError> {
        let mut references = Vec::with_capacity(job.references.len());
        for reference in &job.references {
            let picture = tokio::select! {
                () = self.cancel.cancelled() => {
                    return Err(JobError::Generator(GenerateError::Cancelled));
                }
                picture = self.client.reference(reference) => picture,
            };
            references.push(picture.map_err(|why| JobError::Reference(reference.position, why))?);
        }
        let mut request = GenerateRequest::new(
            job.prompt.clone(),
            job.width,
            job.height,
            job.upload.max_bytes,
        )
        .with_negative_prompt(job.negative_prompt.clone())
        .with_run_label(job.id.to_string())
        .with_references(references);
        request.seed = job.seed;
        self.generator
            .generate(request, self.cancel.clone())
            .await
            .map_err(JobError::Generator)
    }

    /// One progress beat. True when the server says to stop.
    async fn beat(&self, id: uuid::Uuid, stage: &str) -> bool {
        let body = Progress {
            stage: stage.to_owned(),
            percent: None,
        };
        match self.client.post(&protocol::progress_path(id), &body).await {
            Ok(response) => response
                .json::<ProgressAnswer>()
                .await
                .map(|a| a.cancel)
                .unwrap_or(false),
            // The job is no longer this worker's: stop it.
            Err(CallError::Refused(StatusCode::NOT_FOUND | StatusCode::GONE, _))
            | Err(CallError::KeyRefused) => true,
            // A missed beat is not a reason to stop; the next may land.
            Err(_) => false,
        }
    }

    async fn upload(&self, job: &ClaimedJob, image: GeneratedImage) -> Result<(), String> {
        let url = self
            .client
            .url(&job.upload.url)
            .map_err(|_| "bad upload address".to_owned())?;
        let mut request = self
            .client
            .http
            .put(url)
            .header(reqwest::header::CONTENT_TYPE, image.content_type)
            .body(image.bytes);
        if let Some(seed) = image.seed_used {
            request = request.header(protocol::SEED_USED_HEADER, seed.to_string());
        }
        let response = request.send().await.map_err(|e| network_reason(&e))?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        let code = response
            .json::<Refusal>()
            .await
            .map(|r| r.code)
            .unwrap_or_default();
        Err(format!("{status} {code}"))
    }
}

/// One second doubling to thirty; says once per streak that it is retrying.
struct Backoff {
    min: Duration,
    max: Duration,
    current: Option<Duration>,
}

impl Backoff {
    fn new(min: Duration, max: Duration) -> Self {
        Self {
            min,
            max,
            current: None,
        }
    }

    fn note(&self, e: &CallError) {
        if self.current.is_none() {
            let reason = match e {
                CallError::Network(reason) => reason.clone(),
                CallError::Refused(status, code) => format!("{status} {code}"),
                other => format!("{other:?}"),
            };
            tracing::warn!("cannot reach the server ({reason}); retrying");
        }
    }

    fn next(&mut self) -> Duration {
        let next = match self.current {
            None => self.min,
            Some(d) => (d * 2).min(self.max),
        };
        self.current = Some(next);
        next
    }

    fn reset(&mut self) {
        if self.current.take().is_some() {
            tracing::info!("reached the server again");
        }
    }
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
