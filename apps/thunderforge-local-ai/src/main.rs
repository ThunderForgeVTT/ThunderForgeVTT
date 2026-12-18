//! `thunderforge-local-ai`: the local AI suite's worker (spec 112).
//!
//! - `run`: connect to the ThunderForge server with a worker key and make the
//!   pictures its owner asks for, on the local ComfyUI.
//! - `check`: ComfyUI answers, the workflow loads, the server knows the key.
//!   Exits non-zero with the reason.
//!
//! Configuration is flags or environment (data-model.md, Worker
//! configuration). It logs to stdout and sends no telemetry of its own.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use thunderforge_imagegen::ImageGenerator;
use thunderforge_imagegen::comfyui::ComfyUi;
use thunderforge_imagegen::mem::MemGenerator;
use thunderforge_imagegen::protocol::NegativePromptSupport;
use thunderforge_imagegen::worker::{self, Stopped, WorkerConfig};
use thunderforge_imagegen::workflow::Workflow;
use tokio_util::sync::CancellationToken;
use url::Url;

#[derive(Parser)]
#[command(
    name = "thunderforge-local-ai",
    version,
    about = "ThunderForge's local AI suite: makes pictures on this machine's GPU for your ThunderForge profile"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Connect to the server and make pictures until stopped.
    Run(Options),
    /// Check ComfyUI, the workflow and the key, then exit.
    Check(Options),
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum GeneratorKind {
    Comfyui,
    /// A flat test picture; only in debug builds or a test stack.
    Mem,
}

#[derive(Args, Clone)]
struct Options {
    /// The ThunderForge instance's public URL.
    #[arg(long = "server", env = "THUNDERFORGE_URL")]
    server: Url,
    /// The worker key from Profile → Connections.
    #[arg(
        long = "key",
        env = "THUNDERFORGE_LOCAL_AI_KEY",
        hide_env_values = true
    )]
    key: Option<String>,
    /// A file holding the worker key.
    #[arg(long = "key-file", env = "THUNDERFORGE_LOCAL_AI_KEY_FILE")]
    key_file: Option<PathBuf>,
    /// The local ComfyUI.
    #[arg(
        long = "comfyui",
        env = "COMFYUI_URL",
        default_value = "http://127.0.0.1:8188"
    )]
    comfyui: Url,
    /// The API-format workflow file.
    #[arg(
        long = "workflow",
        env = "IMAGEGEN_WORKFLOW",
        default_value = "workflows/flux1-schnell-fp8.api.json"
    )]
    workflow: PathBuf,
    /// The node whose images are the result, when the workflow has several.
    #[arg(long = "output-node", env = "IMAGEGEN_OUTPUT_NODE")]
    output_node: Option<String>,
    /// What to call the model, for each picture's record.
    #[arg(
        long = "model-label",
        env = "IMAGEGEN_MODEL_LABEL",
        default_value = "FLUX.1 [schnell] fp8"
    )]
    model_label: String,
    /// What the model does with a "leave out" description: `honoured` or
    /// `ignored`. Overrides the workflow's own statement; empty keeps it.
    #[arg(long = "negative-prompt", env = "IMAGEGEN_NEGATIVE_PROMPT")]
    negative_prompt: Option<String>,
    /// Jobs at once (the server caps it at 4).
    #[arg(long = "capacity", env = "IMAGEGEN_CAPACITY", default_value_t = 1)]
    capacity: u8,
    /// Which generator makes the pictures.
    #[arg(
        long = "generator",
        env = "IMAGEGEN_GENERATOR",
        value_enum,
        default_value = "comfyui"
    )]
    generator: GeneratorKind,
    /// With the test generator: how long each picture takes.
    #[arg(
        long = "mem-delay-ms",
        env = "IMAGEGEN_MEM_DELAY_MS",
        default_value_t = 0
    )]
    mem_delay_ms: u64,
    /// Log each job's description (off by default).
    #[arg(long = "log-prompts", env = "IMAGEGEN_LOG_PROMPTS")]
    log_prompts: bool,
}

/// The `--negative-prompt` setting: unset or empty is `None`.
fn negative_prompt_setting(raw: Option<&str>) -> Result<Option<NegativePromptSupport>, String> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(word) => NegativePromptSupport::parse(word).map(Some).ok_or_else(|| {
            format!("IMAGEGEN_NEGATIVE_PROMPT is {word:?}; it takes honoured or ignored")
        }),
    }
}

/// Whether the test generator may be chosen here.
fn test_generator_allowed() -> bool {
    cfg!(debug_assertions) || std::env::var("THUNDERFORGE_TEST_STACK").is_ok_and(|v| v == "1")
}

impl Options {
    fn key(&self) -> Result<String, String> {
        let key = match (&self.key, &self.key_file) {
            (Some(key), _) => key.clone(),
            (None, Some(path)) => std::fs::read_to_string(path)
                .map_err(|e| format!("cannot read the key file: {e}"))?,
            (None, None) => {
                return Err(
                    "no worker key: set THUNDERFORGE_LOCAL_AI_KEY (make one under Profile → Connections)"
                        .into(),
                );
            }
        };
        let key = key.trim().to_owned();
        if !key.starts_with(thunderforge_imagegen::protocol::KEY_PREFIX) {
            return Err("that is not a worker key (they start with tfai_)".into());
        }
        Ok(key)
    }

    fn generator(&self) -> Result<Arc<dyn ImageGenerator>, String> {
        let negative_prompt = negative_prompt_setting(self.negative_prompt.as_deref())?;
        match self.generator {
            GeneratorKind::Mem if !test_generator_allowed() => Err(
                "the test generator is only for debug builds and test stacks (THUNDERFORGE_TEST_STACK=1)"
                    .into(),
            ),
            GeneratorKind::Mem => Ok(Arc::new(
                MemGenerator::new()
                    .with_delay(Duration::from_millis(self.mem_delay_ms))
                    .with_model_label("Test generator")
                    .with_negative_prompt(negative_prompt),
            )),
            GeneratorKind::Comfyui => {
                let bytes = std::fs::read(&self.workflow).map_err(|e| {
                    format!("cannot read the workflow {}: {e}", self.workflow.display())
                })?;
                let workflow = Workflow::load(&bytes, self.output_node.as_deref())
                    .map_err(|e| format!("workflow {}: {e}", self.workflow.display()))?;
                Ok(Arc::new(
                    ComfyUi::new(self.comfyui.clone(), workflow, self.model_label.clone())
                        .with_negative_prompt(negative_prompt),
                ))
            }
        }
    }

    fn config(&self) -> Result<WorkerConfig, String> {
        let mut config = WorkerConfig::new(self.server.clone(), self.key()?);
        config.capacity = self.capacity;
        config.log_prompts = self.log_prompts;
        Ok(config)
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let outcome = match cli.command {
        Command::Run(options) => run(options).await,
        Command::Check(options) => check(options).await,
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("thunderforge-local-ai: {reason}");
            ExitCode::FAILURE
        }
    }
}

async fn run(options: Options) -> Result<(), String> {
    let config = options.config()?;
    let generator = options.generator()?;
    if let Err(e) = generator.health().await {
        tracing::warn!("{e}; starting anyway and retrying as jobs arrive");
    }
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        stop.cancel();
    });
    #[cfg(unix)]
    {
        let stop = shutdown.clone();
        tokio::spawn(async move {
            if let Ok(mut term) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                term.recv().await;
                stop.cancel();
            }
        });
    }
    match worker::run(config, generator, shutdown).await {
        Stopped::Shutdown => Ok(()),
        Stopped::KeyRefused => Err(
            "the server refused the worker key (revoked or mistyped); make a new one under Profile → Connections"
                .into(),
        ),
    }
}

// `check` answers on stdout: it is a command a person runs and reads.
#[allow(clippy::print_stdout)]
async fn check(options: Options) -> Result<(), String> {
    let config = options.config()?;
    let generator = options.generator()?;
    let answer = worker::check(&config, generator.as_ref()).await?;
    let info = generator.describe();
    println!(
        "ok: connected as {} ({}; leave out: {})",
        answer.key_name,
        info.model_label,
        info.negative_prompt
            .map_or("not stated", NegativePromptSupport::as_str)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use thunderforge_imagegen::protocol::NegativePromptSupport::{Honoured, Ignored};

    #[test]
    fn the_leave_out_setting_reads_two_words_and_treats_empty_as_unset() {
        assert_eq!(negative_prompt_setting(None), Ok(None));
        assert_eq!(negative_prompt_setting(Some("")), Ok(None));
        assert_eq!(negative_prompt_setting(Some("  ")), Ok(None));
        assert_eq!(negative_prompt_setting(Some("ignored")), Ok(Some(Ignored)));
        assert_eq!(
            negative_prompt_setting(Some("Honoured")),
            Ok(Some(Honoured))
        );
        let err = negative_prompt_setting(Some("yes")).unwrap_err();
        assert!(err.contains("IMAGEGEN_NEGATIVE_PROMPT"), "{err}");
    }

    fn options(args: &[&str]) -> Options {
        let mut argv = vec![
            "thunderforge-local-ai",
            "run",
            "--server",
            "http://127.0.0.1:9",
            "--key",
            "tfai_x",
        ];
        argv.extend_from_slice(args);
        match Cli::try_parse_from(argv).unwrap().command {
            Command::Run(o) | Command::Check(o) => o,
        }
    }

    #[test]
    fn the_setting_overrides_the_workflow_and_unset_keeps_it() {
        let flux = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/workflows/flux1-schnell-fp8.api.json"
        );
        let kept = options(&["--workflow", flux, "--negative-prompt", ""]);
        assert_eq!(
            kept.generator().unwrap().describe().negative_prompt,
            Some(Ignored)
        );
        let over = options(&["--workflow", flux, "--negative-prompt", "honoured"]);
        assert_eq!(
            over.generator().unwrap().describe().negative_prompt,
            Some(Honoured)
        );
        let bad = options(&["--workflow", flux, "--negative-prompt", "maybe"]);
        assert!(bad.generator().is_err());
    }

    #[test]
    fn the_test_generator_says_nothing_unless_told() {
        let silent = options(&["--generator", "mem"]);
        assert_eq!(silent.generator().unwrap().describe().negative_prompt, None);
        let told = options(&["--generator", "mem", "--negative-prompt", "ignored"]);
        assert_eq!(
            told.generator().unwrap().describe().negative_prompt,
            Some(Ignored)
        );
    }
}
