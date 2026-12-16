use crate::cli::Options;
use crate::shots::{Capture, Shots};
use bsr_engine::objects::colors::ObjectColors;
use bsr_engine::{Gpu, Renderer};
use bsr_format::bsor::Replay;
use bsr_game::Game;
use std::path::Path;

pub struct ExtClock {
    pub game_dts: Vec<(f32, f32)>,
    pub game_clock: Option<(f64, f64)>,
    pub at: Option<(f64, u32, u64)>,
}

impl ExtClock {
    /// The game's deltaTime is capped at maximumDeltaTime (0.3 s); frames.csv logs a frame's
    /// interval before AudioTimeSyncController moves the song time, so a row's song time is the
    /// previous frame's.
    pub fn new(run_dts: &[(f32, f32)], song_dt: bool) -> ExtClock {
        let game_dts = if song_dt {
            Vec::new()
        } else {
            run_dts
                .windows(2)
                .filter(|w| w[1].0 != w[0].0)
                .map(|w| (w[1].0, w[0].1.min(0.3)))
                .collect()
        };
        ExtClock {
            game_dts,
            game_clock: None,
            at: None,
        }
    }

    /// FramerateManager under the harness's FPFC VSync: the display's refresh rate, so the run's
    /// frame rate; the synthetic warm-up's 90 without the run's frames.
    pub fn target_fps(run_dts: &[(f32, f32)]) -> i32 {
        let mut dts: Vec<f32> = run_dts
            .iter()
            .map(|d| d.1)
            .filter(|dt| (1e-6..=0.2).contains(dt))
            .collect();
        bsr_engine::ext::interquartile_rate(&mut dts).unwrap_or(90)
    }

    fn game_dt(&self, song: f64) -> Option<f32> {
        let at = self
            .game_dts
            .partition_point(|g| (g.0 as f64) < song - 5e-4);
        self.game_dts
            .get(at)
            .filter(|g| (g.0 as f64 - song).abs() < 5e-4)
            .map(|g| g.1)
    }
}

pub fn attach(
    renderer: &mut Renderer,
    gpu: &Gpu,
    options: &Options,
    game: &Game,
    replay: &Replay,
    colors: ObjectColors,
) {
    let Some(lib) = &options.ext.library else {
        return;
    };
    let bridge = bsr_engine::ext::LibraryBridge::open(Path::new(lib))
        .unwrap_or_else(|e| panic!("--ext {lib}: {e}"));
    let name = renderer
        .set_ext(&gpu.device, &gpu.queue, Some(Box::new(bridge)))
        .unwrap_or_else(|e| panic!("--ext {lib}: {e}"));
    println!("extension: {name}");
    // the poses are a frame late, as BeatLeader's replayer shows them in the game
    if let Some(ext) = renderer.ext.as_mut() {
        ext.frozen_frames = true;
        ext.pose_lag = !options.ext.no_lag;
        ext.sync_pipelines = true;
    }
    renderer.ext_eye = bsr_ext::Eye::Desktop;
    let scheme = [colors.saber_a, colors.saber_b];
    renderer.ext_send(
        &gpu.device,
        &gpu.queue,
        &bsr_ext::Message::Replay(bsr_engine::ext::replay_info(
            game.level(),
            &replay.custom_data,
            0.0,
            &replay.info.modifiers,
            scheme,
            true,
        )),
    );
    renderer.objects.set_ext_events(game.level(), &replay.notes);
    let mut groups: Vec<(bsr_ext::Slot, String, bsr_ext::GroupSettings)> = Vec::new();
    if let Some(p) = &options.ext.setup {
        let doc: serde_json::Value = serde_json::from_slice(
            &std::fs::read(p).unwrap_or_else(|e| panic!("--ext-setup {p}: {e}")),
        )
        .unwrap_or_else(|e| panic!("--ext-setup {p}: {e}"));
        let dir = Path::new(p).parent().unwrap_or(Path::new("."));
        // ReeSabers.json's keys: the player's, not the setup's
        if doc["preferences"].is_object() {
            renderer.ext_send(
                &gpu.device,
                &gpu.queue,
                &bsr_ext::Message::Preferences(bsr_engine::ext::reesabers_json_preferences(
                    &doc["preferences"],
                )),
            );
        }
        for g in bsr_engine::ext::setup_groups(&doc) {
            let file = g.file.unwrap_or_else(|| {
                panic!(
                    "--ext-setup {p}: a group without a local `file` (presetId {}, fileId {})",
                    g.preset_id, g.file_id
                )
            });
            groups.push((
                g.slot,
                dir.join(file).to_string_lossy().into_owned(),
                g.settings,
            ));
        }
    }
    if let Some(p) = &options.ext.preset {
        for hand in 0..2 {
            groups.push((
                bsr_ext::Slot {
                    category: bsr_ext::category::SABERS,
                    hand,
                    index: 0,
                },
                p.clone(),
                bsr_ext::GroupSettings::notes_color(),
            ));
        }
    }
    let mut files: Vec<String> = Vec::new();
    for (slot, file, settings) in &groups {
        let at = match files.iter().position(|f| f == file) {
            Some(at) => at,
            None => {
                let data =
                    std::fs::read(file).unwrap_or_else(|e| panic!("--ext preset {file}: {e}"));
                let name = Path::new(file)
                    .file_name()
                    .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                renderer.ext_send(
                    &gpu.device,
                    &gpu.queue,
                    &bsr_ext::Message::Asset {
                        key: files.len() as u32 + 1,
                        name: &name,
                        data: &data,
                    },
                );
                files.push(file.clone());
                files.len() - 1
            }
        };
        renderer.ext_send(
            &gpu.device,
            &gpu.queue,
            &bsr_ext::Message::Equip {
                slot: *slot,
                asset: at as u32 + 1,
                settings: *settings,
            },
        );
    }
}

impl Shots<'_> {
    /// The harness's freeze: captureSettle + 1 frames per pose at the paused time (dt 0); with the
    /// poses a frame late, one frame more.
    pub fn ext_frames(&mut self, capture: &Capture) -> Option<(u32, u64)> {
        let (t, w, h) = (capture.t, capture.w, capture.h);
        let ext_lag = self.renderer.ext.as_ref().is_some_and(|x| x.pose_lag);
        let shot_debris_freeze = self.renderer.objects.debris_freeze;
        let ext_frames_at_t = if self.options.no_freeze {
            1
        } else {
            (self.settle + 1) * capture.pose_index
        } + u32::from(ext_lag);
        let sent_total = self.renderer.ext.as_ref().map(|x| x.frames_sent())?;
        let sent = match self.ext_clock.at {
            Some((at, n, total)) if at == t && n < ext_frames_at_t && total == sent_total => n,
            _ => 0,
        };
        if sent == 0 {
            let warm: f64 = self.options.ext.warmup;
            let times: Vec<f64> = if self.run_frames.is_empty() {
                let n = (warm * 90.0) as usize;
                (1..=n).rev().map(|k| t - k as f64 / 90.0).collect()
            } else {
                self.run_frames
                    .iter()
                    .map(|&f| f as f64)
                    .filter(|&f| f >= t - warm && f < t - 1e-4)
                    .collect()
            };
            for &tc in &times {
                self.renderer.objects.debris_freeze = None;
                self.game.frame(tc, &mut self.frame);
                self.renderer.objects.update(
                    &self.gpu.device,
                    &self.gpu.queue,
                    self.game.level(),
                    &self.frame,
                );
                if let (Some(x), false) = (
                    self.renderer.ext.as_mut(),
                    self.ext_clock.game_dts.is_empty(),
                ) {
                    // as ExtRenderer::frame: a jump back or of more than MAX_STEP (0.5 s) is a seek
                    let (clock, dt) = match self.ext_clock.game_clock {
                        Some((clock, last)) if (0.0..=0.5).contains(&(tc - last)) => {
                            let dt = self.ext_clock.game_dt(tc).unwrap_or((tc - last) as f32);
                            (clock + dt as f64, Some(dt))
                        }
                        _ => (tc, None),
                    };
                    (x.next_dt, x.next_clock, self.ext_clock.game_clock) =
                        (dt, Some(clock), Some((clock, tc)));
                }
                self.renderer
                    .ext_advance(&self.gpu.device, &self.gpu.queue, w, h);
            }
            if let Some(ext) = self.renderer.ext.as_mut() {
                ext.next_dt = self
                    .crossing_dts
                    .iter()
                    .find(|c| (c.0 - capture.song_time).abs() < 1e-3)
                    .map(|c| c.1);
                // the probe's crossing delta is its song step
                if let Some((clock, last)) = self
                    .ext_clock
                    .game_clock
                    .filter(|_| !self.ext_clock.game_dts.is_empty())
                {
                    let dt = self
                        .ext_clock
                        .game_dt(t)
                        .or(ext.next_dt)
                        .unwrap_or((t - last) as f32);
                    ext.next_dt = Some(dt);
                    self.ext_clock.game_clock = Some((clock + dt as f64, t));
                }
            }
        }
        for at_t in sent + 1..ext_frames_at_t {
            if let (Some(x), Some((clock, _))) = (
                self.renderer.ext.as_mut(),
                self.ext_clock
                    .game_clock
                    .filter(|_| !self.ext_clock.game_dts.is_empty()),
            ) {
                x.next_clock = Some(clock);
            }
            self.renderer.objects.debris_freeze = shot_debris_freeze.map(|(_, dt)| (at_t - 1, dt));
            self.game.frame(t, &mut self.frame);
            self.renderer.objects.update(
                &self.gpu.device,
                &self.gpu.queue,
                self.game.level(),
                &self.frame,
            );
            self.renderer
                .ext_advance(&self.gpu.device, &self.gpu.queue, w, h);
        }
        self.renderer.objects.debris_freeze = shot_debris_freeze;
        self.renderer
            .ext
            .as_ref()
            .map(|x| (ext_frames_at_t - 1, x.frames_sent()))
    }
}
