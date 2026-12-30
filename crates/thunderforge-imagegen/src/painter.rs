//! An image generator that needs no GPU: it paints a flat PNG, for tests and
//! the e2e stack. Switches make it slow, fail, run out of memory, be
//! unreachable or refuse reference pictures; it honours cancellation like a
//! real one. It keeps what it was given, and can write that to a file so an
//! e2e test can read it.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use mbr_imagegen::{
    CancellationToken, GenerateError, GenerateRequest, GeneratedImage, GeneratorInfo,
    ImageGenerator, sha256_fingerprint,
};

/// The painter. Clones share what they were given.
#[derive(Debug, Clone)]
pub struct TestPainter {
    delay: Duration,
    fail: Option<GenerateError>,
    model_label: String,
    references: bool,
    log: Option<PathBuf>,
    given: Arc<Mutex<Vec<GenerateRequest>>>,
}

impl Default for TestPainter {
    fn default() -> Self {
        Self {
            delay: Duration::ZERO,
            fail: None,
            model_label: "Test generator".to_owned(),
            references: true,
            log: None,
            given: Arc::default(),
        }
    }
}

impl TestPainter {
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

    /// Refuses a request with reference pictures, as ComfyUI does.
    pub fn without_references(mut self) -> Self {
        self.references = false;
        self
    }

    /// Appends each request to `path` as one line of JSON: the wording, the
    /// size, the seed used, and the sha256 of each reference in order.
    pub fn with_log(mut self, path: PathBuf) -> Self {
        self.log = Some(path);
        self
    }

    /// Fails every run with `error` (after the delay).
    pub fn failing(mut self, error: GenerateError) -> Self {
        self.fail = Some(error);
        self
    }

    pub fn out_of_memory(self) -> Self {
        self.failing(GenerateError::OutOfMemory)
    }

    pub fn unreachable(self) -> Self {
        self.failing(GenerateError::Unreachable)
    }

    /// Every request so far, in order, those that failed included.
    pub fn given(&self) -> Vec<GenerateRequest> {
        self.given
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn note(&self, req: &GenerateRequest, seed: u64) -> Result<(), GenerateError> {
        let Some(path) = &self.log else {
            return Ok(());
        };
        let line = serde_json::json!({
            "prompt": req.prompt,
            "negativePrompt": req.negative_prompt,
            "width": req.width,
            "height": req.height,
            "seed": seed,
            "references": req.references.iter().map(|r| sha256_fingerprint(r)).collect::<Vec<_>>(),
        });
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()))
            .map_err(|e| GenerateError::Protocol(format!("the test log was not written: {e}")))
    }
}

/// A flat PNG of the asked size, in a colour the seed picks.
pub fn paint(width: u32, height: u32, seed: u64) -> Bytes {
    let colour = [(seed >> 16) as u8, (seed >> 8) as u8, seed as u8];
    let img = image::RgbImage::from_pixel(width, height, image::Rgb(colour));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("a PNG encodes into memory");
    Bytes::from(out.into_inner())
}

impl ImageGenerator for TestPainter {
    fn describe(&self) -> GeneratorInfo {
        GeneratorInfo {
            adapter: "test-painter",
            model_label: self.model_label.clone(),
            workflow_fingerprint: Some(sha256_fingerprint(b"test-painter")),
        }
    }

    async fn health(&self) -> Result<(), GenerateError> {
        match &self.fail {
            Some(GenerateError::Unreachable) => Err(GenerateError::Unreachable),
            _ => Ok(()),
        }
    }

    async fn generate(
        &self,
        req: GenerateRequest,
        cancel: CancellationToken,
    ) -> Result<GeneratedImage, GenerateError> {
        self.given
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(req.clone());
        req.validate()?;
        if !self.references {
            req.refuse_references()?;
        }
        tokio::select! {
            () = cancel.cancelled() => return Err(GenerateError::Cancelled),
            () = tokio::time::sleep(self.delay) => {}
        }
        if let Some(e) = &self.fail {
            return Err(e.clone());
        }
        let seed = req.seed.unwrap_or_else(crate::random_seed);
        self.note(&req, seed)?;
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
        GenerateRequest::new("a stag", 832, 1216, 1 << 20).with_seed(7)
    }

    #[tokio::test]
    async fn paints_the_asked_size_and_reports_the_seed() {
        let image = TestPainter::new()
            .generate(req(), CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(&image.bytes[..4], b"\x89PNG");
        assert_eq!(image.seed_used, Some(7));
        let decoded = image::load_from_memory(&image.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (832, 1216));
    }

    #[tokio::test]
    async fn keeps_and_logs_the_wording_and_the_references_in_order() {
        let log = std::env::temp_dir().join(format!("painter-{}.jsonl", uuid::Uuid::new_v4()));
        let painter = TestPainter::new().with_log(log.clone());
        let references = [Bytes::from_static(b"one"), Bytes::from_static(b"two")];
        painter
            .generate(
                req().with_references(references.clone()),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        painter
            .generate(req(), CancellationToken::new())
            .await
            .unwrap();
        let given = painter.given();
        assert_eq!(given.len(), 2);
        assert_eq!(given[0].prompt, "a stag");
        assert_eq!(given[0].references, references);

        let written = std::fs::read_to_string(&log).unwrap();
        std::fs::remove_file(&log).unwrap();
        let lines: Vec<serde_json::Value> = written
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["prompt"], "a stag");
        assert_eq!(
            lines[0]["references"],
            serde_json::json!([sha256_fingerprint(b"one"), sha256_fingerprint(b"two")])
        );
        assert_eq!(lines[1]["references"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn refuses_references_when_told_it_cannot_use_them() {
        let painter = TestPainter::new().without_references();
        let with = req().with_references([Bytes::from_static(b"one")]);
        assert!(
            painter
                .generate(with, CancellationToken::new())
                .await
                .is_err()
        );
        assert!(
            painter
                .generate(req(), CancellationToken::new())
                .await
                .is_ok()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn cancels_promptly() {
        let painter = TestPainter::new().with_delay(Duration::from_secs(60));
        let cancel = CancellationToken::new();
        let run = tokio::spawn({
            let g = painter.clone();
            let c = cancel.clone();
            async move { g.generate(req(), c).await }
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
        cancel.cancel();
        assert_eq!(run.await.unwrap(), Err(GenerateError::Cancelled));
    }

    #[tokio::test]
    async fn switches() {
        let oom = TestPainter::new().out_of_memory();
        assert_eq!(
            oom.generate(req(), CancellationToken::new()).await,
            Err(GenerateError::OutOfMemory)
        );
        assert_eq!(
            TestPainter::new().unreachable().health().await,
            Err(GenerateError::Unreachable)
        );
        let mut tiny = req();
        tiny.max_bytes = 10;
        assert!(matches!(
            TestPainter::new()
                .generate(tiny, CancellationToken::new())
                .await,
            Err(GenerateError::BadOutput(_))
        ));
    }
}
