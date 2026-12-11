use bsr_engine::side_views::SideView;
use std::path::{Path, PathBuf};

pub struct Options {
    pub pair: PathBuf,
    pub envs: PathBuf,
    /// The packs' ASTC builds, for `--textures astc`.
    pub astc_envs: PathBuf,
    pub textures: TexturePath,
    pub out: PathBuf,
    pub shots: Option<Vec<usize>>,
    pub repeat: usize,
    pub path_map: Option<Vec<(String, String)>>,
    pub frames_file: Option<String>,
    pub texture_overrides: Vec<String>,
    pub chroma: bsr_game::ChromaSettings,
    pub no_freeze_rule: bool,
    pub no_fixed_steps: bool,
    pub no_bloom: bool,
    pub no_screen_displacement: bool,
    pub no_smoke: bool,
    pub no_effects: bool,
    pub arc_intensity: f32,
    pub strobe_filter: bool,
    pub no_arc_clock: bool,
    pub no_lane_rotation: bool,
    pub default_limits: bool,
    pub vulkan: bool,
    pub shader_clock: Option<f32>,
    pub engine_ab: Option<u32>,
    pub no_bundles: bool,
    pub anti_aliasing: Option<u32>,
    pub mirror_quality: Option<u32>,
    pub hide_parts: Vec<String>,
    pub side_views: Vec<(usize, SideView)>,
    pub side_fullscreen: Option<usize>,
    pub hide_nodes: Vec<String>,
    pub node_positions: Vec<(String, Vec<f32>)>,
    pub list_parts: bool,
    pub no_anim_clock: bool,
    pub no_collisions: bool,
    pub no_particle_dump: bool,
    pub no_objects: bool,
    pub no_debris: bool,
    pub trails: bool,
    pub trail_intensity: Option<f32>,
    pub objects_ab: u32,
    pub hide_objects: Vec<String>,
    /// The viewer's hidden object kinds (`objects::hidden` bits), as its settings set them.
    pub hidden_objects: u32,
    pub no_spectrum: bool,
    pub no_cover: bool,
    pub no_freeze: bool,
    pub no_reference_pin: bool,
    pub no_frame_tracks: bool,
    pub force_fx: Option<Vec<ForcedFx>>,
    pub ext: ExtOptions,
    pub vivify: VivifyOptions,
    pub diagnostics: Diagnostics,
}

/// How the environment's textures reach the GPU: the device's features left out decide it, as on a
/// device without them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexturePath {
    /// BC blocks as exported (desktops).
    Bc,
    /// No BC: the packs' ASTC builds (the iPad).
    Astc,
    /// Neither BC nor ASTC: BC decoded to RGBA8.
    Rgba,
}

impl TexturePath {
    pub fn without_features(self) -> wgpu::Features {
        match self {
            TexturePath::Bc => wgpu::Features::empty(),
            TexturePath::Astc => wgpu::Features::TEXTURE_COMPRESSION_BC,
            TexturePath::Rgba => {
                wgpu::Features::TEXTURE_COMPRESSION_BC | wgpu::Features::TEXTURE_COMPRESSION_ASTC
            }
        }
    }
}

pub struct ForcedFx {
    pub kind: String,
    pub group: Option<i32>,
    pub value: f32,
}

pub struct ExtOptions {
    pub library: Option<String>,
    pub setup: Option<String>,
    pub preset: Option<String>,
    pub no_lag: bool,
    pub warmup: f64,
    pub song_dt: bool,
}

#[cfg_attr(not(feature = "vivify"), allow(dead_code))]
pub struct VivifyOptions {
    pub full_layout: bool,
    pub max_textures: Option<u32>,
    pub anim_colors: Option<u32>,
    pub ambient: Option<Option<[f32; 3]>>,
    pub mpb: Option<Vec<(String, [f32; 4])>>,
    pub no_probes: bool,
    pub no_shadows: bool,
    pub no_stencil: bool,
    pub hide_materials: Vec<String>,
    pub split: bool,
    pub split_nowait: bool,
    pub off: bool,
    pub game_version: Option<String>,
    pub harness_play: Option<(u32, u32, f32)>,
    pub path_hz: Option<f64>,
    pub shaders: Option<String>,
    pub prime_all: bool,
    pub ab: bool,
    pub no_game_seeds: bool,
    pub no_audio_dump: bool,
    pub audio_ours: bool,
    pub audio_link_cmp: bool,
    pub audio_link_reversed: bool,
    pub audio_link_replay_frames: bool,
    pub audio_link_dump: bool,
    pub no_collisions: bool,
    pub no_history: bool,
    pub dump_before: Option<String>,
    pub particle_states: Option<String>,
    pub frame_report: bool,
    pub digest: bool,
    pub cost: bool,
    pub probe_dump: Option<String>,
    pub dump_render_textures: Option<String>,
    pub dump_render_textures_raw: Option<String>,
    pub uniforms: Option<String>,
}

pub struct Diagnostics {
    pub fx: bool,
    pub fx_scan: Option<String>,
    pub debris_scan: bool,
    pub sparkles_scan: bool,
    pub sparkles_pairs: bool,
    pub track_sweep: Option<f64>,
    pub chroma: bool,
    pub spectrum: bool,
    pub particles: bool,
    pub particle_states: Option<String>,
    pub render_bench: Option<usize>,
    pub fire: bool,
    pub debris: bool,
    pub tiles: bool,
    pub arcs: bool,
    pub walls: bool,
    pub transforms: bool,
    pub time_tracks: bool,
    pub mirror: bool,
    pub tubes: bool,
    pub collisions: bool,
    pub reflections: bool,
    pub tube_name: Option<String>,
    pub units: Option<String>,
    pub node: Option<String>,
    pub ids: bool,
    pub split: Option<Vec<String>>,
    pub dump_fog: bool,
    pub no_png: bool,
}

struct Args<'a>(&'a [String]);

impl Args<'_> {
    fn value(&self, name: &str) -> Option<String> {
        self.0
            .iter()
            .position(|a| a == name)
            .and_then(|i| self.0.get(i + 1))
            .cloned()
    }

    fn flag(&self, name: &str) -> bool {
        self.0.iter().any(|a| a == name)
    }

    fn list(&self, name: &str) -> Vec<String> {
        self.value(name)
            .into_iter()
            .flat_map(|s| s.split(',').map(str::to_string).collect::<Vec<_>>())
            .collect()
    }
}

impl Options {
    pub fn parse(args: &[String]) -> Options {
        let a = Args(args);
        let envs = PathBuf::from(a.value("--envs").unwrap_or_else(|| "web/envs".into()));
        Options {
            pair: PathBuf::from(a.value("--pair").expect("--pair <cmp dir>")),
            astc_envs: a.value("--astc-envs").map_or_else(
                || envs.parent().unwrap_or(Path::new(".")).join("envs-astc"),
                PathBuf::from,
            ),
            envs,
            textures: match a.value("--textures").as_deref() {
                None | Some("bc") => TexturePath::Bc,
                Some("astc") => TexturePath::Astc,
                Some("rgba") => TexturePath::Rgba,
                Some(v) => panic!("--textures bc|astc|rgba, not {v}"),
            },
            out: PathBuf::from(a.value("--out").unwrap_or_else(|| "shots".into())),
            shots: a
                .value("--shots")
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect()),
            repeat: a.value("--repeat").map_or(1, |v| v.parse().unwrap()),
            path_map: a.value("--path-map").map(|spec| {
                spec.split(';')
                    .filter(|s| !s.is_empty())
                    .map(|s| {
                        s.split_once('=')
                            .map(|(f, t)| (f.to_string(), t.to_string()))
                            .expect("--path-map <from>=<to>[;...]")
                    })
                    .collect()
            }),
            frames_file: a.value("--frames"),
            texture_overrides: a.list("--tex-override"),
            chroma: bsr_game::ChromaSettings {
                events_disabled: a.flag("--no-chroma-events"),
                environment_disabled: a.flag("--no-chroma-environment"),
                note_colors_disabled: a.flag("--no-chroma-note-colors"),
            },
            no_freeze_rule: a.flag("--no-freeze-rule"),
            no_fixed_steps: a.flag("--no-fixed-steps"),
            no_bloom: a.flag("--no-bloom"),
            no_screen_displacement: a.flag("--no-screen-displacement"),
            no_smoke: a.flag("--no-smoke"),
            no_effects: a.flag("--no-effects"),
            arc_intensity: a
                .value("--arc-visibility")
                .map_or(1.0, |v| match v.as_str() {
                    "none" => 0.0,
                    "low" => 0.5,
                    "standard" => 1.0,
                    "high" => 1.5,
                    _ => panic!("--arc-visibility none|low|standard|high"),
                }),
            strobe_filter: a.flag("--strobe-filter"),
            no_arc_clock: a.flag("--no-arc-clock"),
            no_lane_rotation: a.flag("--no-lane-rotation"),
            default_limits: a.flag("--default-limits"),
            vulkan: a.flag("--vulkan"),
            shader_clock: a
                .value("--shader-clock")
                .map(|v| v.parse().expect("--shader-clock")),
            engine_ab: a
                .value("--engine-ab")
                .map(|bits| bits.parse().expect("--engine-ab <bits>")),
            no_bundles: a.flag("--no-bundles"),
            anti_aliasing: a.value("--aa").map(|aa| {
                let level: u32 = aa.parse().expect("--aa <0|4>");
                assert!(level == 0 || level == 4, "--aa <0|4>");
                level
            }),
            mirror_quality: a.value("--mirror-quality").map(|q| {
                ["off", "medium", "high"]
                    .iter()
                    .position(|n| *n == q)
                    .expect("--mirror-quality off|medium|high") as u32
            }),
            hide_parts: a.list("--hide-parts"),
            side_views: a
                .list("--side-views")
                .into_iter()
                .map(|v| {
                    let (i, d) = match v.as_str() {
                        "back" => (0, SideView::BACK),
                        "right" => (1, SideView::RIGHT),
                        "top" => (2, SideView::TOP),
                        _ => panic!("--side-views: unknown view {v}"),
                    };
                    (i, SideView { enabled: true, ..d })
                })
                .collect(),
            side_fullscreen: a.value("--side-fullscreen").map(|v| {
                ["back", "right", "top"]
                    .iter()
                    .position(|n| *n == v)
                    .expect("--side-fullscreen back|right|top")
            }),
            hide_nodes: a.list("--hide"),
            node_positions: a
                .value("--node-pos")
                .into_iter()
                .flat_map(|s| s.split(';').map(str::to_string).collect::<Vec<_>>())
                .map(|spec| {
                    let (name, v) = spec.split_once('=').expect("--node-pos <name>=x,y,z");
                    let position: Vec<f32> = v
                        .split(',')
                        .map(|x| x.parse().expect("--node-pos x,y,z"))
                        .collect();
                    (name.to_string(), position)
                })
                .collect(),
            list_parts: a.flag("--list-parts"),
            no_anim_clock: a.flag("--no-anim-clock"),
            no_collisions: a.flag("--no-coll"),
            no_particle_dump: a.flag("--no-particle-dump"),
            no_objects: a.flag("--no-objects"),
            no_debris: a.flag("--no-debris"),
            trails: a.flag("--trails"),
            trail_intensity: a
                .value("--trail-intensity")
                .map(|v| v.parse().expect("--trail-intensity <x>")),
            objects_ab: a
                .value("--objects-ab")
                .map_or(0, |v| v.parse().expect("--objects-ab <bits>")),
            hide_objects: a.list("--hide-objects"),
            hidden_objects: a
                .value("--hidden-objects")
                .map_or(0, |v| v.parse().expect("--hidden-objects <bits>")),
            no_spectrum: a.flag("--no-spectrum"),
            no_cover: a.flag("--no-cover"),
            no_freeze: a.flag("--no-freeze"),
            no_reference_pin: a.flag("--no-ref-pin"),
            no_frame_tracks: a.flag("--no-frame-tracks"),
            force_fx: a.value("--force-fx").map(|force| {
                force
                    .split(',')
                    .filter_map(|spec| {
                        let (kind, v) = spec.split_once('=')?;
                        let value: f32 = v.parse().expect("--force-fx <kind>=<value>");
                        let (kind, group) = kind
                            .split_once('@')
                            .map_or((kind, None), |(k, g)| (k, g.parse::<i32>().ok()));
                        Some(ForcedFx {
                            kind: kind.to_string(),
                            group,
                            value,
                        })
                    })
                    .collect()
            }),
            ext: ExtOptions {
                library: a.value("--ext"),
                setup: a.value("--ext-setup"),
                preset: a.value("--ext-preset"),
                no_lag: a.flag("--ext-no-lag"),
                warmup: a
                    .value("--ext-warmup")
                    .map_or(1.0, |v| v.parse().expect("--ext-warmup <seconds>")),
                song_dt: a.flag("--ext-song-dt"),
            },
            vivify: VivifyOptions::parse(&a),
            diagnostics: Diagnostics {
                fx: a.flag("--fx"),
                fx_scan: a.value("--fx-scan"),
                debris_scan: a.flag("--debris-scan"),
                sparkles_scan: a.flag("--sparkles-scan"),
                sparkles_pairs: a.flag("--sparkles-pairs"),
                track_sweep: a
                    .value("--track-sweep")
                    .map(|v| v.parse::<f64>().expect("--track-sweep <end seconds>")),
                chroma: a.flag("--chroma"),
                spectrum: a.flag("--spectrum"),
                particles: a.flag("--particles"),
                particle_states: a.value("--particle-states"),
                render_bench: a
                    .value("--render-bench")
                    .map(|v| v.parse::<usize>().expect("--render-bench <n>").max(1)),
                fire: a.flag("--fire"),
                debris: a.flag("--debris"),
                tiles: a.flag("--tiles"),
                arcs: a.flag("--arcs"),
                walls: a.flag("--walls"),
                transforms: a.flag("--transforms"),
                time_tracks: a.flag("--time-tracks"),
                mirror: a.flag("--mirror"),
                tubes: a.flag("--tubes"),
                collisions: a.flag("--coll"),
                reflections: a.flag("--refl"),
                tube_name: a.value("--tube-name"),
                units: a.value("--units"),
                node: a.value("--node"),
                ids: a.flag("--ids"),
                split: a
                    .value("--split")
                    .map(|spec| spec.split(',').map(str::to_string).collect()),
                dump_fog: a.flag("--dump-fog"),
                no_png: a.flag("--no-png"),
            },
        }
    }
}

impl VivifyOptions {
    fn parse(a: &Args) -> VivifyOptions {
        VivifyOptions {
            full_layout: a.flag("--vivify-full-layout"),
            max_textures: a
                .value("--vivify-max-textures")
                .map(|n| n.parse().expect("--vivify-max-textures <n>")),
            anim_colors: a
                .value("--vivify-anim-colors")
                .map(|mode| match mode.as_str() {
                    "raw" => 1,
                    "hdr" => 2,
                    "nonhdr" => 3,
                    _ => 0,
                }),
            ambient: a.value("--vivify-ambient").map(|spec| {
                let c: Vec<f32> = spec.split(',').filter_map(|x| x.parse().ok()).collect();
                (c.len() == 3).then(|| [c[0], c[1], c[2]])
            }),
            mpb: a.value("--vivify-mpb").map(|spec| {
                spec.split(';')
                    .filter_map(|e| {
                        let (n, vals) = e.split_once('=')?;
                        let mut f = [0.0f32; 4];
                        for (k, x) in vals.split(',').take(4).enumerate() {
                            f[k] = x.parse().ok()?;
                        }
                        Some((n.to_string(), f))
                    })
                    .collect()
            }),
            no_probes: a.flag("--vivify-no-probes"),
            no_shadows: a.flag("--vivify-no-shadows"),
            no_stencil: a.flag("--vivify-no-stencil"),
            hide_materials: a
                .value("--vivify-hide-materials")
                .map(|s| s.split(',').map(str::to_string).collect())
                .unwrap_or_default(),
            split: a.flag("--vivify-split"),
            split_nowait: a.flag("--vivify-split-nowait"),
            off: a.flag("--no-vivify"),
            game_version: a.value("--vivify-game-version"),
            harness_play: harness_play(a),
            path_hz: vivify_path_hz(a),
            shaders: a.value("--vivify-shaders"),
            prime_all: a.flag("--vivify-prime-all"),
            ab: a.flag("--vivify-ab"),
            no_game_seeds: a.flag("--vivify-no-game-seeds"),
            no_audio_dump: a.flag("--vivify-no-audio-dump"),
            audio_ours: a.flag("--vivify-audio-ours"),
            audio_link_cmp: a.flag("--audio-link-cmp"),
            audio_link_reversed: a.flag("--audio-link-reversed"),
            audio_link_replay_frames: a.flag("--audio-link-replay-frames"),
            audio_link_dump: a.flag("--audio-link-dump"),
            no_collisions: a.flag("--vivify-no-collisions"),
            no_history: a.flag("--vivify-no-history"),
            dump_before: a.value("--vivify-dump-before"),
            particle_states: a.value("--vivify-particle-states"),
            frame_report: a.flag("--vivify-frame"),
            digest: a.flag("--vivify-digest"),
            cost: a.flag("--vivify-cost"),
            probe_dump: a.value("--vivify-probe-dump"),
            dump_render_textures: a.value("--vivify-dump-rt"),
            dump_render_textures_raw: a.value("--vivify-dump-rt-raw"),
            uniforms: a.value("--vivify-uniforms"),
        }
    }
}

/// The pcref harness plays between freezes in its desktop window; Vivify sizes its declared
/// textures from the first frame's source.
#[cfg(feature = "vivify")]
fn harness_play(a: &Args) -> Option<(u32, u32, f32)> {
    let s =
        a.0.windows(2)
            .find(|w| w[0] == "--vivify-harness-play")
            .map(|w| w[1].clone())?;
    let (size, fov) = s
        .split_once(':')
        .map_or((s.as_str(), "90"), |(a, b)| (a, b));
    let (w, h) = size
        .split_once('x')
        .expect("--vivify-harness-play WxH[:fov]");
    Some((
        w.parse().expect("width"),
        h.parse().expect("height"),
        fov.parse().expect("fov"),
    ))
}

#[cfg(not(feature = "vivify"))]
fn harness_play(_: &Args) -> Option<(u32, u32, f32)> {
    None
}

#[cfg(feature = "vivify")]
fn vivify_path_hz(a: &Args) -> Option<f64> {
    a.value("--vivify-path-hz")
        .map(|hz| hz.parse::<f64>().expect("--vivify-path-hz <hz>"))
}

#[cfg(not(feature = "vivify"))]
fn vivify_path_hz(_: &Args) -> Option<f64> {
    None
}
