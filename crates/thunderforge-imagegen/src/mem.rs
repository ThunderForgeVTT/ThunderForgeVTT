//! An image generator that needs no GPU: it paints a flat PNG, for tests and
//! the e2e stack. Switches make it slow, fail, run out of memory or be
//! unreachable; it honours cancellation like a real one.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use tokio_util::sync::CancellationToken;

use crate::{GenerateError, GenerateRequest, GeneratedImage, GeneratorInfo, ImageGenerator};

/// How a [`MemGenerator`] behaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Paint,
    Fail(GenerateError),
}

#[derive(Debug, Clone)]
pub struct MemGenerator {
    delay: Duration,
    mode: Mode,
    model_label: String,
    negative_prompt: Option<crate::protocol::NegativePromptSupport>,
    runs: Arc<AtomicUsize>,
}

impl Default for MemGenerator {
    fn default() -> Self {
        Self {
            delay: Duration::ZERO,
            mode: Mode::Paint,
            model_label: "Test generator".to_owned(),
            negative_prompt: None,
            runs: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl MemGenerator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes `delay` to make each picture.
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn with_model_label(mut self, label: impl Into<String>) -> Self {
        self.model_label = label.into();
        self
    }

    /// What it says it does with a "leave out" description (spec 116), so
    /// tests can play either kind of model. `None`: it does not say.
    pub fn with_negative_prompt(
        mut self,
        support: Option<crate::protocol::NegativePromptSupport>,
    ) -> Self {
        self.negative_prompt = support;
        self
    }

    /// Fails every run with `error` (after the delay).
    pub fn failing(mut self, error: GenerateError) -> Self {
        self.mode = Mode::Fail(error);
        self
    }

    pub fn out_of_memory(self) -> Self {
        self.failing(GenerateError::OutOfMemory)
    }

    pub fn unreachable(self) -> Self {
        self.failing(GenerateError::Unreachable)
    }

    /// How many runs have started.
    pub fn runs(&self) -> usize {
        self.runs.load(Ordering::SeqCst)
    }
}

/// A flat PNG, a quarter of the asked size (at least 16 px a side), in a
/// colour the seed picks.
pub fn paint(width: u32, height: u32, seed: u64) -> Bytes {
    let (w, h) = ((width / 4).max(16), (height / 4).max(16));
    let colour = [(seed >> 16) as u8, (seed >> 8) as u8, seed as u8];
    let img = image::RgbImage::from_pixel(w, h, image::Rgb(colour));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("a PNG encodes into memory");
    Bytes::from(out.into_inner())
}

#[async_trait::async_trait]
impl ImageGenerator for MemGenerator {
    fn describe(&self) -> GeneratorInfo {
        GeneratorInfo {
            adapter: "mem",
            model_label: self.model_label.clone(),
            workflow_fingerprint: Some(crate::sha256_fingerprint(b"mem")),
            negative_prompt: self.negative_prompt,
        }
    }

    async fn health(&self) -> Result<(), GenerateError> {
        match &self.mode {
            Mode::Fail(GenerateError::Unreachable) => Err(GenerateError::Unreachable),
            _ => Ok(()),
        }
    }

    async fn generate(
        &self,
        req: GenerateRequest,
        cancel: CancellationToken,
    ) -> Result<GeneratedImage, GenerateError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        tokio::select! {
            () = cancel.cancelled() => return Err(GenerateError::Cancelled),
            () = tokio::time::sleep(self.delay) => {}
        }
        if let Mode::Fail(e) = &self.mode {
            return Err(e.clone());
        }
        let seed = req.seed.unwrap_or_else(crate::random_seed);
        let bytes = paint(req.width, req.height, seed);
        if bytes.len() as u64 > req.max_bytes {
            return Err(GenerateError::BadOutput("the picture is too large".into()));
        }
        Ok(GeneratedImage {
            bytes,
            content_type: "image/png".to_owned(),
            seed_used: Some(seed),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> GenerateRequest {
        GenerateRequest {
            prompt: "a stag".into(),
            negative_prompt: String::new(),
            width: 1024,
            height: 1024,
            seed: Some(7),
            run_label: "job".into(),
            max_bytes: 1 << 20,
        }
    }

    #[tokio::test]
    async fn paints_a_png_and_reports_the_seed() {
        let image = MemGenerator::new()
            .generate(req(), CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(&image.bytes[..4], b"\x89PNG");
        assert_eq!(image.seed_used, Some(7));
        let decoded = image::load_from_memory(&image.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (256, 256));
    }

    #[tokio::test(start_paused = true)]
    async fn cancels_promptly() {
        let generator = MemGenerator::new().with_delay(Duration::from_secs(60));
        let cancel = CancellationToken::new();
        let run = tokio::spawn({
            let g = generator.clone();
            let c = cancel.clone();
            async move { g.generate(req(), c).await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        cancel.cancel();
        assert_eq!(run.await.unwrap(), Err(GenerateError::Cancelled));
    }

    #[tokio::test]
    async fn switches() {
        let oom = MemGenerator::new().out_of_memory();
        assert_eq!(
            oom.generate(req(), CancellationToken::new()).await,
            Err(GenerateError::OutOfMemory)
        );
        assert_eq!(
            MemGenerator::new().unreachable().health().await,
            Err(GenerateError::Unreachable)
        );
        let mut tiny = req();
        tiny.max_bytes = 10;
        assert!(matches!(
            MemGenerator::new()
                .generate(tiny, CancellationToken::new())
                .await,
            Err(GenerateError::BadOutput(_))
        ));
    }
}
