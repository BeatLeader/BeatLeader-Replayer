use crate::cli::Options;
use crate::diagnostics;
use crate::ext::ExtClock;
use crate::particles::particle_handoff;
use crate::pcref::Pair;
use crate::readback::{camera_from_view, mean_diff, mean_rgb, read_rgba};
use crate::song::Song;
use bsr_engine::{Gpu, Renderer};
use bsr_game::{FrameState, Game, LightFrame, LightShow, ReplayTrack};
use serde_json::Value;

pub struct Shots<'a> {
    pub options: &'a Options,
    pub pair: &'a Pair,
    pub pack: &'a bsr_pack::Pack<'a>,
    pub gpu: &'a Gpu,
    pub format: wgpu::TextureFormat,
    pub renderer: Renderer,
    pub game: Game,
    pub show: LightShow,
    pub track: ReplayTrack,
    pub song: Song,
    pub frame: FrameState,
    pub lights: LightFrame,
    pub run_frames: Vec<f32>,
    pub frame_times: bsr_particles::FrameTimes,
    pub freezes: Vec<(f64, Value)>,
    pub probe_clocks: Vec<(f64, f32)>,
    pub first_clock: Option<f64>,
    pub crossing_dts: Vec<(f64, f32)>,
    pub settle: u32,
    pub ext_clock: ExtClock,
    #[cfg(feature = "vivify")]
    pub vivify: crate::vivify::VivifyShots,
    pub totals: Vec<(f64, f64)>,
}

pub struct Capture {
    pub n: usize,
    pub song_time: f64,
    pub pose_index: u32,
    pub t: f64,
    pub w: u32,
    pub h: u32,
    pub texture: wgpu::Texture,
    pub target: wgpu::TextureView,
}

impl Shots<'_> {
    pub fn shoot(&mut self, k: usize, shot: &Value) {
        let n = k + 1;
        if self.options.shots.as_ref().is_some_and(|o| !o.contains(&n)) {
            return;
        }
        let t_shot = shot["songTime"].as_f64().unwrap();
        let pose_index = self.pair.shots()[..k]
            .iter()
            .rev()
            .take_while(|s| s["songTime"].as_f64() == Some(t_shot))
            .count() as u32
            + 1;
        self.renderer.objects.debris_freeze = if self.options.no_freeze {
            None
        } else {
            Some(((self.settle + 1) * pose_index, 0.0))
        };
        self.renderer.shader_clock_offset = self
            .options
            .shader_clock
            .or_else(|| {
                self.probe_clocks
                    .iter()
                    .find(|c| (c.0 - t_shot).abs() < 0.01)
                    .map(|c| c.1)
            })
            .unwrap_or(0.0);
        // a Vivify map's shaders read Unity's raw _Time.y (timeSinceLevelLoad): the clock above
        // minus _TimeHelperOffset.y
        if let Some(vivify) = &mut self.renderer.vivify {
            let settings = &self.options.vivify;
            vivify.time_helper_offset = self
                .freezes
                .iter()
                .find(|(s, _)| (s - t_shot).abs() < 0.01)
                .and_then(|(_, j)| j["clocks"]["timeHelperOffset"][1].as_f64())
                .unwrap_or(0.0) as f32;
            if let Some(ambient) = settings.ambient {
                vivify.ambient_override = ambient;
            }
            if let Some(mpb) = &settings.mpb {
                vivify.mpb_override = mpb.clone();
            }
            vivify.probes_off = settings.no_probes;
            vivify.shadows_off = settings.no_shadows;
            vivify.stencil_off = settings.no_stencil;
            vivify.hide_materials = settings.hide_materials.clone();
        }
        self.anchor_particles(t_shot);
        let t = self
            .run_frames
            .iter()
            .copied()
            .filter(|&x| x as f64 >= t_shot - 1e-4)
            .fold(f32::INFINITY, f32::min)
            .min((t_shot + 0.1) as f32) as f64;
        let t = if t.is_finite() { t } else { t_shot };
        #[cfg(feature = "vivify")]
        self.vivify_shot_hold(shot["frame"].as_u64(), t);
        #[cfg(feature = "vivify")]
        self.vivify_capture_state(t_shot, t, pose_index);
        let (w, h) = (
            shot["width"].as_u64().unwrap() as u32,
            shot["height"].as_u64().unwrap() as u32,
        );
        let view: Vec<f64> = shot["views"][0]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let proj: Vec<f64> = shot["projections"][0]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let (pos, rot) = camera_from_view(&view);
        self.renderer.camera.position = pos;
        self.renderer.camera.rotation = rot;
        self.renderer.camera.fov_y = shot["fov"]
            .as_f64()
            .unwrap_or_else(|| (2.0 * (1.0 / proj[5]).atan()).to_degrees())
            as f32;
        self.renderer.camera.near = 0.01;
        self.renderer.camera.far = 20000.0;
        let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = texture.create_view(&Default::default());
        let capture = Capture {
            n,
            song_time: t_shot,
            pose_index,
            t,
            w,
            h,
            texture,
            target,
        };
        self.renderer.objects.shot_freeze = (!self.run_frames.is_empty()).then_some(t as f32);
        #[cfg(feature = "vivify")]
        self.vivify_videos(shot["file"].as_str().unwrap_or(""));
        #[cfg(feature = "vivify")]
        self.vivify_earlier_frames(&capture);
        let ext_mark = self.ext_frames(&capture);
        let cpu = self.render(&capture);
        #[cfg(feature = "vivify")]
        self.vivify_main_light_log(t_shot);
        if let (Some((n, total)), Some(ext)) = (ext_mark, self.renderer.ext.as_ref()) {
            self.ext_clock.at =
                Some((t, n + (ext.frames_sent() - total) as u32, ext.frames_sent()));
        }
        diagnostics::renders::after_render(self);
        let pixels = read_rgba(self.gpu, &capture.texture, w, h);
        if let Some(groups) = &self.options.diagnostics.split {
            diagnostics::renders::split(self, &capture, shot, groups, &pixels);
        }
        if self.options.diagnostics.survey {
            diagnostics::survey::shot(self, &capture, shot, &pixels);
        }
        #[cfg(feature = "vivify")]
        self.vivify_ab(&capture);
        if self.options.diagnostics.dump_fog {
            diagnostics::renders::dump_fog(self, n);
        }
        self.compare(&capture, shot, &pixels, cpu);
    }

    fn anchor_particles(&mut self, t_shot: f64) {
        let shader_off = self
            .probe_clocks
            .iter()
            .find(|c| (c.0 - t_shot).abs() < 0.01)
            .map(|c| c.1 as f64);
        let (mut particle_clock, seeds) = particle_handoff(
            if self.options.no_particle_dump {
                &[]
            } else {
                &self.freezes
            },
            t_shot,
            shader_off,
            self.first_clock,
        );
        if self.options.no_reference_pin {
            particle_clock.reference_time = None;
        }
        let mut frame_times = self.frame_times.clone();
        frame_times.freeze_time = Some(t_shot);
        if let Some(particles) = self.renderer.particles_mut() {
            particles.clock = particle_clock;
            let log = particles.setup_game_random(t_shot, Some(&seeds), Some(&frame_times));
            if self.options.diagnostics.particles {
                println!("  particle clock {:?}", particles.clock);
                for l in log {
                    println!("  {l}");
                }
            }
        }
    }

    #[cfg(feature = "vivify")]
    pub fn advance_to(&mut self, t: f64) {
        self.game.frame(t, &mut self.frame);
        self.show.frame(t, &mut self.lights);
        if let Some(heck) = self.game.level().heck.as_deref() {
            self.show
                .frame_tracks(heck, self.game.track_frame(), &mut self.lights);
        }
        self.renderer
            .apply_light_frame(&self.gpu.queue, self.show.rig(), &self.lights);
        self.renderer.objects.update(
            &self.gpu.device,
            &self.gpu.queue,
            self.game.level(),
            &self.frame,
        );
        if let Some(vivify) = self.renderer.vivify.as_mut() {
            vivify.set_tracks(self.game.level(), self.game.track_frame(), t as f32);
        }
    }

    fn render(&mut self, capture: &Capture) -> Vec<f64> {
        let (n, t, w, h) = (capture.n, capture.t, capture.w, capture.h);
        let mut cpu = Vec::new();
        for _ in 0..self.options.repeat.max(1) {
            let started = std::time::Instant::now();
            self.game.frame(t, &mut self.frame);
            if self.options.arc_intensity != 1.0 {
                self.frame
                    .arcs
                    .iter_mut()
                    .for_each(|a| a.intensity *= self.options.arc_intensity);
            }
            // the frame crossing the capture reads the song's AudioSource already paused (zero
            // samples: ProcessSamples decays once)
            if self.song.spectrogram.has_pcm() {
                let bands = *self.song.spectrogram.at_paused(
                    t as f32,
                    &self.run_frames,
                    self.track.time_scale,
                    Some(t as f32),
                );
                self.renderer.set_spectrum(&self.gpu.queue, &bands);
                self.show.set_spectrum(&bands);
                if self.options.diagnostics.spectrum {
                    println!("  spectrum {:.3?}", &bands[..]);
                }
            }
            self.show.frame(t, &mut self.lights);
            if let Some(heck) = self
                .game
                .level()
                .heck
                .as_deref()
                .filter(|_| !self.options.no_frame_tracks)
            {
                self.show
                    .frame_tracks(heck, self.game.track_frame(), &mut self.lights);
            }
            if let Some(force) = &self.options.force_fx {
                for forced in force {
                    for (i, f) in self.show.rig().fx.iter().enumerate() {
                        if format!("{:?}", f.kind).contains(forced.kind.as_str())
                            && forced.group.is_none_or(|g| g == f.group_id as i32)
                        {
                            self.lights.fx[i][0] = forced.value;
                        }
                    }
                }
                self.show.refresh_fx_toggles(&mut self.lights);
            }
            let c_lights = started.elapsed().as_secs_f64() * 1000.0;
            self.renderer
                .apply_light_frame(&self.gpu.queue, self.show.rig(), &self.lights);
            self.renderer.objects.update(
                &self.gpu.device,
                &self.gpu.queue,
                self.game.level(),
                &self.frame,
            );
            if let Some(vivify) = self.renderer.vivify.as_mut() {
                vivify.set_tracks(self.game.level(), self.game.track_frame(), t as f32);
            }
            let states = &self.options.diagnostics.particle_states;
            if let (Some(_), Some(particles)) = (states, self.renderer.particles_mut()) {
                particles.debug = Some(Vec::new());
            }
            #[cfg(feature = "vivify")]
            if let (Some(part), Some(v)) = (
                self.options.vivify.particle_states.clone(),
                self.renderer.vivify.as_mut(),
            ) {
                v.particle_debug = Some((part, Vec::new()));
            }
            let c_objects = started.elapsed().as_secs_f64() * 1000.0;
            if let (Some(x), Some((clock, _))) = (
                self.renderer.ext.as_mut(),
                self.ext_clock
                    .game_clock
                    .filter(|_| !self.ext_clock.game_dts.is_empty()),
            ) {
                x.next_clock = Some(clock);
            }
            self.renderer.render(
                &self.gpu.device,
                &self.gpu.queue,
                &capture.target,
                w,
                h,
                t as f32,
            );
            cpu.push(started.elapsed().as_secs_f64() * 1000.0);
            let nowait = self.options.vivify.split_nowait;
            if nowait || self.options.vivify.split {
                let c_render = started.elapsed().as_secs_f64() * 1000.0;
                if !nowait {
                    let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
                }
                let c_gpu = started.elapsed().as_secs_f64() * 1000.0;
                println!(
                    "vivify split, shot {n}: game+lights {c_lights:.3}, objects {:.3}, render {:.3}, gpu wait {:.3} (ms)",
                    c_objects - c_lights,
                    c_render - c_objects,
                    c_gpu - c_render
                );
            }
            #[cfg(feature = "vivify")]
            self.vivify_render_dumps(capture);
            diagnostics::renders::per_render(self, capture);
        }
        cpu
    }

    fn compare(&mut self, capture: &Capture, shot: &Value, pixels: &[u8], mut cpu: Vec<f64>) {
        let (n, t, w, h) = (capture.n, capture.t, capture.w, capture.h);
        let out = &self.options.out;
        if !self.options.diagnostics.no_png {
            let path = out.join(format!("shot-{n}.png"));
            image::save_buffer(&path, pixels, w, h, image::ExtendedColorType::Rgba8).expect("png");
        }
        let game_png = self.pair.run_dir.join(shot["file"].as_str().unwrap());
        let game_img = image::open(&game_png).map(|i| i.to_rgba8()).ok();
        let web_png = std::fs::read_dir(self.pair.dir.join("web"))
            .ok()
            .and_then(|d| {
                d.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .find(|p| p.to_string_lossy().ends_with(&format!("-cap-{n}.png")))
            });
        let web_img = web_png
            .and_then(|p| image::open(p).ok())
            .map(|i| i.to_rgba8());
        let d_game = game_img
            .as_ref()
            .filter(|g| g.width() == w && g.height() == h)
            .map(|g| mean_diff(pixels, g.as_raw()));
        let d_web = web_img
            .as_ref()
            .filter(|g| g.width() == w && g.height() == h)
            .map(|g| mean_diff(pixels, g.as_raw()));
        let d_js = match (&game_img, &web_img) {
            (Some(g), Some(wi)) if g.dimensions() == wi.dimensions() => {
                Some(mean_diff(g.as_raw(), wi.as_raw()))
            }
            _ => None,
        };
        let ours = mean_rgb(pixels);
        let theirs = game_img.as_ref().map(|g| mean_rgb(g.as_raw()));
        cpu.sort_by(|a, b| a.total_cmp(b));
        let (psys, pdrawn) = self.renderer.particle_stats();
        println!(
            "shot {n} t {t:.2} pose {}: vs game {:.2}  vs JS {:.2}  (JS vs game {:.2})  rgb ours {:.1}/{:.1}/{:.1} game {}  cpu {:.2} ms  particles {pdrawn} ({psys} systems)",
            shot["pose"].as_str().unwrap_or("?"),
            d_game.unwrap_or(f64::NAN),
            d_web.unwrap_or(f64::NAN),
            d_js.unwrap_or(f64::NAN),
            ours[0],
            ours[1],
            ours[2],
            theirs.map_or("-".into(), |g| format!("{:.1}/{:.1}/{:.1}", g[0], g[1], g[2])),
            cpu[cpu.len() / 2]
        );
        self.totals
            .push((d_game.unwrap_or(f64::NAN), d_js.unwrap_or(f64::NAN)));
    }

    pub fn finish(&self) {
        let totals = &self.totals;
        if !totals.is_empty() {
            let n = totals.len() as f64;
            println!(
                "mean vs game {:.2}, JS vs game {:.2}",
                totals.iter().map(|x| x.0).sum::<f64>() / n,
                totals.iter().map(|x| x.1).sum::<f64>() / n
            );
        }
    }
}
