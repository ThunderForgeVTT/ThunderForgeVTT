//! `likeness` (spec 129): paints a reference sheet per character, the views of
//! a place, then pictures from them, into a local folder. A person looks and
//! decides whether the likeness is good enough. Nothing here judges it.
//!
//! The cast file is `{"library": …, "storyboard": …}`, both as
//! `mbr-storyboard` reads them; the wording is that crate's, as it is on the
//! server.

use std::path::{Path, PathBuf};
use std::time::Instant;

use bytes::Bytes;
use clap::Args;
use mbr_storyboard::{Library, Storyboard};
use serde::Deserialize;
use thunderforge_imagegen::imagegen::{
    CancellationToken, DynImageGenerator, GenerateRequest, ImageGenerator as _,
};

use crate::GeneratorOptions;

/// Wide, for three views side by side, a room, or a scene.
const SIZE: (u32, u32) = (1216, 832);
const MAX_BYTES: u64 = 32 << 20;

#[derive(Args, Clone)]
pub struct Options {
    /// The cast file.
    #[arg(
        long = "cast",
        default_value = "specs/129-consistent-pictures/likeness/cast.json"
    )]
    cast: PathBuf,
    /// The folder the pictures go in, made if it is missing.
    #[arg(long = "out", default_value = "likeness-out")]
    out: PathBuf,
    /// Paint again with another seed to see how much luck is in it.
    #[arg(long = "seed", default_value_t = 1)]
    seed: u64,
    #[command(flatten)]
    generator: GeneratorOptions,
}

#[derive(Deserialize)]
struct Cast {
    library: Library,
    storyboard: Storyboard,
}

struct Painter<'a> {
    generator: DynImageGenerator,
    out: &'a Path,
    seed: u64,
}

impl Painter<'_> {
    /// Paints one picture from the files named, and gives its file name.
    #[allow(clippy::print_stdout)]
    async fn paint(
        &self,
        name: &str,
        prompt: &str,
        references: &[String],
    ) -> Result<String, String> {
        let mut pictures = Vec::with_capacity(references.len());
        for file in references {
            let path = self.out.join(file);
            let bytes =
                std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            pictures.push(Bytes::from(bytes));
        }
        let request = GenerateRequest::new(prompt, SIZE.0, SIZE.1, MAX_BYTES)
            .with_seed(self.seed)
            .with_references(pictures);
        let started = Instant::now();
        let image = self
            .generator
            .generate(request, CancellationToken::new())
            .await
            .map_err(|e| format!("{name}: {e}"))?;
        let file = format!("{name}.png");
        let path = self.out.join(&file);
        std::fs::write(&path, &image.bytes)
            .and_then(|()| std::fs::write(path.with_extension("txt"), prompt))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        tracing::info!(
            "{} ({:.1} s, from {})",
            path.display(),
            started.elapsed().as_secs_f32(),
            if references.is_empty() {
                "words alone".to_owned()
            } else {
                references.join(", ")
            }
        );
        Ok(file)
    }
}

pub async fn paint(options: Options) -> Result<(), String> {
    let file = options.cast.display();
    let bytes = std::fs::read(&options.cast).map_err(|e| format!("cannot read {file}: {e}"))?;
    let Cast {
        mut library,
        storyboard,
    } = serde_json::from_slice(&bytes).map_err(|e| format!("{file}: {e}"))?;
    let generator = options.generator.choose()?.generator;
    generator.health().await.map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&options.out)
        .map_err(|e| format!("cannot make {}: {e}", options.out.display()))?;
    let painter = Painter {
        generator,
        out: &options.out,
        seed: options.seed,
    };
    let look = storyboard.look.as_str();

    for who in &mut library.characters {
        let name = format!("sheet-{}", who.key);
        let prompt = who.sheet_prompt(look, false);
        who.sheet = Some(painter.paint(&name, &prompt, &[]).await?);
    }
    for place in &mut library.places {
        for i in 0..place.views.len() {
            let view = &place.views[i];
            let name = format!("view-{}-{}", place.key, view.key);
            let prompt = place.view_prompt(view, look);
            place.views[i].picture = Some(painter.paint(&name, &prompt, &[]).await?);
        }
    }
    let shots = storyboard
        .scenes
        .iter()
        .flat_map(|scene| scene.shots.iter().map(move |shot| (scene, shot)));
    for (n, (scene, shot)) in shots.enumerate() {
        let painting = library
            .painting(look, scene, shot)
            .map_err(|e| format!("{file}: {e}"))?;
        let name = format!("picture-{}", n + 1);
        painter
            .paint(&name, &painting.prompt, &painting.references)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    use super::*;
    use crate::{Cli, Command};

    /// The shipped cast, over the test painter: every sheet and view is
    /// painted from words, and every picture from all it names, in order.
    #[tokio::test]
    async fn the_shipped_cast_paints_sheets_views_and_pictures_from_them() {
        let dir = std::env::temp_dir().join(format!("likeness-{}", std::process::id()));
        let log = dir.join("log.jsonl");
        std::fs::create_dir_all(&dir).unwrap();
        let cast = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../specs/129-consistent-pictures/likeness/cast.json"
        );
        let cli = Cli::try_parse_from([
            "thunderforge-local-ai",
            "likeness",
            "--backend",
            "mem",
            "--cast",
            cast,
            "--out",
            dir.to_str().unwrap(),
            "--mem-log",
            log.to_str().unwrap(),
        ])
        .unwrap();
        let Command::Likeness(options) = cli.command else {
            panic!("argv says likeness");
        };
        paint(options).await.unwrap();
        let counts: Vec<usize> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|line| {
                let line: serde_json::Value = serde_json::from_str(line).unwrap();
                line["references"].as_array().unwrap().len()
            })
            .collect();
        // Three sheets, two views, then the seven pictures.
        assert_eq!(counts, [0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 4]);
        assert!(dir.join("sheet-maren.png").exists());
        assert!(dir.join("picture-7.png").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
