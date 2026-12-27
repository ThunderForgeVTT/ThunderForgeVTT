//! `thunderforge-local-ai`: the local AI suite's worker (spec 112).
//!
//! - `run`: connect to the ThunderForge server with a worker key and make the
//!   pictures its owner asks for, on this machine's image server.
//! - `check`: the image server answers, the server knows the key. Exits
//!   non-zero with the reason.
//! - `likeness`: paint a cast and a place, then pictures from them, into a
//!   local folder, to judge by eye (spec 129). No ThunderForge server.
//!
//! The image server is stable-diffusion.cpp's `sd-server` unless
//! `IMAGEGEN_BACKEND` says otherwise (ADR-129). ComfyUI still works, without
//! reference pictures.
//!
//! Configuration is flags or environment (data-model.md, Worker
//! configuration). It logs to stdout and sends no telemetry of its own.

mod likeness;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use thunderforge_imagegen::imagegen::workflow::Workflow;
use thunderforge_imagegen::imagegen::{ComfyUi, DynImageGenerator, ImageGenerator, SdServer};
use thunderforge_imagegen::painter::TestPainter;
use thunderforge_imagegen::protocol::{NegativePromptSupport, ReferenceSupport};
use thunderforge_imagegen::statement;
use thunderforge_imagegen::worker::{self, Stopped, WorkerConfig};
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
    /// Check the image server and the key, then exit.
    Check(Options),
    /// Paint a cast, a place and pictures from them into a folder, to judge
    /// the likeness by eye. Uses no ThunderForge server.
    Likeness(likeness::Options),
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Backend {
    /// stable-diffusion.cpp's server. Paints from reference pictures.
    SdServer,
    /// ComfyUI with a workflow file. No reference pictures.
    Comfyui,
    /// A flat test picture; only in debug builds or a test stack.
    Mem,
}

impl Backend {
    /// The model the suite sets up for it.
    fn model_label(self) -> &'static str {
        match self {
            Self::SdServer => "FLUX.2 [klein] 4B",
            Self::Comfyui => "FLUX.1 [schnell] fp8",
            Self::Mem => "Test generator",
        }
    }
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
    /// Jobs at once (the server caps it at 4).
    #[arg(long = "capacity", env = "IMAGEGEN_CAPACITY", default_value_t = 1)]
    capacity: u8,
    /// Log each job's description (off by default).
    #[arg(long = "log-prompts", env = "IMAGEGEN_LOG_PROMPTS")]
    log_prompts: bool,
    #[command(flatten)]
    generator: GeneratorOptions,
}

/// What makes the pictures.
#[derive(Args, Clone)]
struct GeneratorOptions {
    /// Which image server makes the pictures.
    #[arg(
        long = "backend",
        env = "IMAGEGEN_BACKEND",
        value_enum,
        default_value = "sd-server"
    )]
    backend: Backend,
    /// The local stable-diffusion.cpp server.
    #[arg(
        long = "sd-server",
        env = "SD_SERVER_URL",
        default_value = "http://127.0.0.1:8080"
    )]
    sd_server: Url,
    /// The local ComfyUI.
    #[arg(
        long = "comfyui",
        env = "COMFYUI_URL",
        default_value = "http://127.0.0.1:8188"
    )]
    comfyui: Url,
    /// With ComfyUI: the API-format workflow file.
    #[arg(
        long = "workflow",
        env = "IMAGEGEN_WORKFLOW",
        default_value = "workflows/flux1-schnell-fp8.api.json"
    )]
    workflow: PathBuf,
    /// The node whose images are the result, when the workflow has several.
    #[arg(long = "output-node", env = "IMAGEGEN_OUTPUT_NODE")]
    output_node: Option<String>,
    /// What to call the model, for each picture's record. Unset or empty: the
    /// model the suite sets up for the backend.
    #[arg(long = "model-label", env = "IMAGEGEN_MODEL_LABEL")]
    model_label: Option<String>,
    /// What the model does with a "leave out" description: `honoured` or
    /// `ignored`. Unset or empty: what the workflow file states, or `ignored`
    /// for the sd-server backend's model.
    #[arg(long = "negative-prompt", env = "IMAGEGEN_NEGATIVE_PROMPT")]
    negative_prompt: Option<String>,
    /// With the test generator: how long each picture takes.
    #[arg(
        long = "mem-delay-ms",
        env = "IMAGEGEN_MEM_DELAY_MS",
        default_value_t = 0
    )]
    mem_delay_ms: u64,
    /// With the test generator: append each request to this file, one line of
    /// JSON each.
    #[arg(long = "mem-log", env = "IMAGEGEN_MEM_LOG")]
    mem_log: Option<PathBuf>,
    /// With the test generator: act as one that cannot use reference pictures.
    #[arg(long = "mem-no-references", env = "IMAGEGEN_MEM_NO_REFERENCES")]
    mem_no_references: bool,
}

/// The generator, and what the worker tells the server about it.
struct Chosen {
    generator: DynImageGenerator,
    negative_prompt: Option<NegativePromptSupport>,
    references: ReferenceSupport,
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

    fn config(&self, chosen: &Chosen) -> Result<WorkerConfig, String> {
        let mut config = WorkerConfig::new(self.server.clone(), self.key()?);
        config.capacity = self.capacity;
        config.log_prompts = self.log_prompts;
        config.negative_prompt = chosen.negative_prompt;
        config.references = Some(chosen.references);
        Ok(config)
    }
}

impl GeneratorOptions {
    fn model_label(&self) -> &str {
        self.model_label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| self.backend.model_label())
    }

    fn choose(&self) -> Result<Chosen, String> {
        let told = negative_prompt_setting(self.negative_prompt.as_deref())?;
        match self.backend {
            Backend::Mem if !test_generator_allowed() => Err(
                "the test generator is only for debug builds and test stacks (THUNDERFORGE_TEST_STACK=1)"
                    .into(),
            ),
            Backend::Mem => {
                let mut painter = TestPainter::new()
                    .with_delay(Duration::from_millis(self.mem_delay_ms))
                    .with_model_label(self.model_label());
                if let Some(log) = &self.mem_log {
                    painter = painter.with_log(log.clone());
                }
                let mut references = ReferenceSupport::Supported;
                if self.mem_no_references {
                    painter = painter.without_references();
                    references = ReferenceSupport::Unsupported;
                }
                Ok(Chosen {
                    generator: DynImageGenerator::new(painter),
                    negative_prompt: told,
                    references,
                })
            }
            Backend::SdServer => Ok(Chosen {
                generator: DynImageGenerator::new(
                    SdServer::new(self.sd_server.clone(), self.model_label())
                        .map_err(|e| format!("SD_SERVER_URL: {e}"))?,
                ),
                // FLUX.2 [klein] runs at guidance 1, where "leave out" text
                // has no effect.
                negative_prompt: told.or(Some(NegativePromptSupport::Ignored)),
                references: ReferenceSupport::Supported,
            }),
            Backend::Comfyui => {
                let file = self.workflow.display();
                let bytes = std::fs::read(&self.workflow)
                    .map_err(|e| format!("cannot read the workflow {file}: {e}"))?;
                let workflow = Workflow::load(&bytes, self.output_node.as_deref())
                    .map_err(|e| format!("workflow {file}: {e}"))?;
                let stated = statement::negative_prompt(&workflow)
                    .map_err(|e| format!("workflow {file}: {e}"))?;
                Ok(Chosen {
                    generator: DynImageGenerator::new(
                        ComfyUi::new(self.comfyui.clone(), workflow, self.model_label())
                            .map_err(|e| format!("COMFYUI_URL: {e}"))?,
                    ),
                    negative_prompt: told.or(stated),
                    references: ReferenceSupport::Unsupported,
                })
            }
        }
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
        Command::Likeness(options) => likeness::paint(options).await,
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
    let chosen = options.generator.choose()?;
    let config = options.config(&chosen)?;
    if let Err(e) = chosen.generator.health().await {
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
    match worker::run(config, chosen.generator, shutdown).await {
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
    let chosen = options.generator.choose()?;
    let config = options.config(&chosen)?;
    let answer = worker::check(&config, &chosen.generator).await?;
    println!(
        "ok: connected as {} ({}; leave out: {}; reference pictures: {})",
        answer.key_name,
        chosen.generator.describe().model_label,
        chosen
            .negative_prompt
            .map_or("not stated", NegativePromptSupport::as_str),
        chosen.references.as_str(),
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
            Command::Likeness(_) => unreachable!("argv says run"),
        }
    }

    fn chosen(args: &[&str]) -> Chosen {
        options(args).generator.choose().unwrap()
    }

    const FLUX: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/workflows/flux1-schnell-fp8.api.json"
    );

    #[test]
    fn the_default_is_the_reference_painter_and_says_so() {
        let options = options(&[]);
        let chosen = options.generator.choose().unwrap();
        let info = chosen.generator.describe();
        assert_eq!(info.adapter, "sd-server");
        assert_eq!(info.model_label, "FLUX.2 [klein] 4B");
        let config = options.config(&chosen).unwrap();
        assert_eq!(config.references, Some(ReferenceSupport::Supported));
        assert_eq!(config.negative_prompt, Some(Ignored));
    }

    #[test]
    fn comfyui_still_works_and_says_it_has_no_references() {
        let options = options(&["--backend", "comfyui", "--workflow", FLUX]);
        let chosen = options.generator.choose().unwrap();
        let info = chosen.generator.describe();
        assert_eq!(info.adapter, "comfyui");
        assert_eq!(info.model_label, "FLUX.1 [schnell] fp8");
        let config = options.config(&chosen).unwrap();
        assert_eq!(config.references, Some(ReferenceSupport::Unsupported));
    }

    #[test]
    fn a_model_label_is_kept_and_an_empty_one_is_unset() {
        let named = chosen(&["--model-label", "My model"]);
        assert_eq!(named.generator.describe().model_label, "My model");
        let empty = chosen(&["--model-label", ""]);
        assert_eq!(empty.generator.describe().model_label, "FLUX.2 [klein] 4B");
    }

    #[test]
    fn the_setting_overrides_the_workflow_and_unset_keeps_it() {
        let with = |word: &str| {
            options(&[
                "--backend",
                "comfyui",
                "--workflow",
                FLUX,
                "--negative-prompt",
                word,
            ])
            .generator
            .choose()
        };
        assert_eq!(with("").unwrap().negative_prompt, Some(Ignored));
        assert_eq!(with("honoured").unwrap().negative_prompt, Some(Honoured));
        assert!(with("maybe").is_err());
    }

    #[test]
    fn the_test_painter_can_stand_in_for_either_kind() {
        let silent = chosen(&["--backend", "mem"]);
        assert_eq!(silent.negative_prompt, None);
        assert_eq!(silent.references, ReferenceSupport::Supported);
        let told = chosen(&[
            "--backend",
            "mem",
            "--negative-prompt",
            "ignored",
            "--mem-no-references",
        ]);
        assert_eq!(told.negative_prompt, Some(Ignored));
        assert_eq!(told.references, ReferenceSupport::Unsupported);
    }
}
