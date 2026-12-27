//! Vivify's VideoPlayers in the shots: each clip decoded as the app decodes it, its frame the one the capture's log
//! names for the shot's PNG.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use bsr_engine::Renderer;
use bsr_video::{Input, VideoElement};

use crate::cli::Options;
use crate::pcref::Pair;
use crate::shots::Shots;

/// A clip's frame as BSQBenchmark logs it at a capture.
struct Recorded {
    file: String,
    clip: String,
    frame: i64,
    fps: f64,
}

#[derive(Default)]
pub struct Videos {
    on: bool,
    recorded: Vec<Recorded>,
    elements: HashMap<usize, Option<VideoElement>>,
    scratch: Vec<u8>,
}

/// Before the load: the engine makes the video RenderTextures only with a decoder.
pub fn video_targets(options: &Options) -> bool {
    let on = !options.vivify.off && !options.vivify.no_video && bsr_video::NO_DECODER.is_none();
    if on {
        bsr_engine::vivify::video::set_video_targets(true);
    }
    on
}

impl Videos {
    pub fn new(renderer: &Renderer, pair: &Pair, on: bool) -> Videos {
        let players = renderer
            .vivify
            .as_ref()
            .map_or(0, |v| v.video_players().len());
        if players == 0 {
            return Videos::default();
        }
        if let (false, Some(why)) = (on, bsr_video::NO_DECODER) {
            println!("vivify video: {players} players, no decoder here ({why}): the materials' default texture");
        }
        let log = std::fs::read_to_string(pair.run_dir.join("bsipa.log")).unwrap_or_default();
        Videos {
            on,
            recorded: log.lines().filter_map(recorded).collect(),
            ..Videos::default()
        }
    }
}

/// "capture: video at <png>: <path> (<clip>): time <t> s, frame <n>/<count> at <fps> fps, ..."
fn recorded(line: &str) -> Option<Recorded> {
    let rest = &line[line.find("capture: video at ")? + "capture: video at ".len()..];
    let (file, rest) = rest.split_once(": ")?;
    let end = rest.find("): time ")?;
    let clip = &rest[rest[..end].rfind(" (")? + 2..end];
    let after = &rest[end..];
    let frame = &after[after.find(", frame ")? + ", frame ".len()..];
    let (frame, after) = frame.split_once('/')?;
    let fps = &after[after.find(" at ")? + " at ".len()..];
    Some(Recorded {
        file: file.to_string(),
        clip: clip.to_string(),
        frame: frame.parse().ok()?,
        fps: fps.split_whitespace().next()?.parse().ok()?,
    })
}

impl Shots<'_> {
    /// The frame each clip showed in the game's PNG, in the textures its players draw into.
    pub fn vivify_videos(&mut self, file: &str) {
        let videos = &mut self.vivify.videos;
        let Some(vivify) = self.renderer.vivify.as_ref().filter(|_| videos.on) else {
            return;
        };
        let players = vivify.video_players();
        let mut clips: Vec<usize> = players.iter().map(|p| p.0).collect();
        clips.dedup();
        for clip in clips {
            let Some((info, bytes)) = vivify.video_clip(clip) else {
                continue;
            };
            let Some(rec) = videos
                .recorded
                .iter()
                .find(|r| r.file == file && r.clip == info.name)
            else {
                println!(
                    "  vivify video: clip {clip} ({}): no frame logged for {file}, not drawn",
                    info.name
                );
                continue;
            };
            let fps = if rec.fps > 0.0 {
                rec.fps
            } else {
                info.frame_rate
            };
            let element = videos.elements.entry(clip).or_insert_with(|| {
                Some(VideoElement::open(Input::Clip(
                    bytes.to_vec(),
                    info.container.clone(),
                )))
            });
            let Some(video) = element.as_mut() else {
                continue;
            };
            let started = Instant::now();
            let target = (rec.frame as f64 + 0.5) / fps;
            let frame = video.frame_at(target, Duration::from_secs(60));
            if let Some(why) = video.failed.take() {
                println!("  vivify video: clip {clip} ({}): {why}", info.name);
                *element = None;
                continue;
            }
            let textures: Vec<usize> = players
                .iter()
                .filter(|p| p.0 == clip)
                .map(|p| p.1)
                .collect();
            let Some(frame) = frame else {
                println!(
                    "  vivify video: clip {clip} frame {} ({file}): the shown frame stays",
                    rec.frame
                );
                continue;
            };
            let written = textures.iter().all(|&t| {
                vivify.write_video_frame(
                    &self.gpu.queue,
                    t,
                    (frame.width, frame.height, &frame.rgba),
                    &mut videos.scratch,
                )
            });
            println!(
                "  vivify video: clip {clip} ({}) frame {} ({file}): ts {:.4} {}x{} {}, {:.0} ms, textures {textures:?}{}",
                info.name,
                rec.frame,
                frame.ts,
                frame.width,
                frame.height,
                if video.hardware { "hardware" } else { "software" },
                started.elapsed().as_secs_f64() * 1000.0,
                if written { "" } else { " (not written)" }
            );
            frame.recycle();
        }
    }
}
