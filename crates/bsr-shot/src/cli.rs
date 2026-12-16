use bsr_engine::side_views::SideView;
use clap::{Arg, Args, Parser, ValueEnum};
use std::convert::Infallible;
use std::num::{ParseFloatError, ParseIntError};
use std::path::{Path, PathBuf};
use std::str::FromStr;

// one value each: clap's derive reads a field typed `Vec<T>` as a repeated switch and
// `Option<Option<T>>` as a switch with an optional value
type ShotNumbers = Vec<usize>;
type PathMap = Vec<(String, String)>;
type ForcedEffects = Vec<ForcedFx>;
type Ambient = Option<[f32; 3]>;
type PropertyOverrides = Vec<(String, [f32; 4])>;

#[derive(Debug, Parser)]
#[command(args_override_self = true, mut_args = values_as_given)]
pub struct Options {
    #[arg(long, value_parser = PathBuf::from_str)]
    pub pair: PathBuf,
    #[arg(long, value_parser = PathBuf::from_str, default_value = "web/envs")]
    pub envs: PathBuf,
    /// The packs' ASTC builds, for `--textures astc`.
    #[arg(long, value_parser = PathBuf::from_str)]
    astc_envs: Option<PathBuf>,
    #[arg(long, value_enum, default_value_t = TexturePath::Bc)]
    pub textures: TexturePath,
    #[arg(long, value_parser = PathBuf::from_str, default_value = "shots")]
    pub out: PathBuf,
    #[arg(long, value_parser = shot_numbers)]
    pub shots: Option<ShotNumbers>,
    #[arg(long, default_value_t = 1)]
    pub repeat: usize,
    #[arg(long, value_parser = path_map)]
    pub path_map: Option<PathMap>,
    #[arg(long = "frames")]
    pub frames_file: Option<String>,
    #[arg(long = "tex-override", value_delimiter = ',')]
    pub texture_overrides: Vec<String>,
    #[arg(long)]
    no_chroma_events: bool,
    #[arg(long)]
    no_chroma_environment: bool,
    #[arg(long)]
    no_chroma_note_colors: bool,
    #[arg(long)]
    pub no_freeze_rule: bool,
    #[arg(long)]
    pub no_fixed_steps: bool,
    #[arg(long)]
    pub no_bloom: bool,
    #[arg(long)]
    pub no_screen_displacement: bool,
    #[arg(long)]
    pub no_smoke: bool,
    #[arg(long)]
    pub no_effects: bool,
    #[arg(long = "arc-visibility", value_parser = arc_intensity, default_value = "standard")]
    pub arc_intensity: f32,
    #[arg(long)]
    pub strobe_filter: bool,
    #[arg(long)]
    pub no_arc_clock: bool,
    #[arg(long)]
    pub no_lane_rotation: bool,
    #[arg(long)]
    pub default_limits: bool,
    #[arg(long)]
    pub vulkan: bool,
    #[arg(long)]
    pub shader_clock: Option<f32>,
    #[arg(long, value_parser = u32::from_str)]
    pub engine_ab: Option<u32>,
    #[arg(long)]
    pub no_bundles: bool,
    #[arg(long = "aa", value_parser = anti_aliasing)]
    pub anti_aliasing: Option<u32>,
    #[arg(long, value_parser = mirror_quality)]
    pub mirror_quality: Option<u32>,
    #[arg(long, value_delimiter = ',')]
    pub hide_parts: Vec<String>,
    #[arg(long, value_delimiter = ',', value_parser = side_view)]
    pub side_views: Vec<(usize, SideView)>,
    #[arg(long, value_parser = side_view_index)]
    pub side_fullscreen: Option<usize>,
    #[arg(long = "hide", value_delimiter = ',')]
    pub hide_nodes: Vec<String>,
    #[arg(long = "node-pos", value_delimiter = ';', value_parser = node_position)]
    pub node_positions: Vec<(String, Vec<f32>)>,
    #[arg(long)]
    pub list_parts: bool,
    #[arg(long)]
    pub no_anim_clock: bool,
    #[arg(long = "no-coll")]
    pub no_collisions: bool,
    #[arg(long)]
    pub no_particle_dump: bool,
    #[arg(long)]
    pub no_objects: bool,
    #[arg(long)]
    pub no_debris: bool,
    #[arg(long)]
    pub trails: bool,
    #[arg(long)]
    pub trail_intensity: Option<f32>,
    #[arg(long, value_parser = u32::from_str, default_value_t = 0)]
    pub objects_ab: u32,
    #[arg(long, value_delimiter = ',')]
    pub hide_objects: Vec<String>,
    /// The viewer's hidden object kinds (`objects::hidden` bits), as its settings set them.
    #[arg(long, value_parser = u32::from_str, default_value_t = 0)]
    pub hidden_objects: u32,
    #[arg(long)]
    pub no_spectrum: bool,
    #[arg(long)]
    pub no_cover: bool,
    #[arg(long)]
    pub no_freeze: bool,
    #[arg(long = "no-ref-pin")]
    pub no_reference_pin: bool,
    #[arg(long)]
    pub no_frame_tracks: bool,
    #[arg(long, value_parser = forced_effects)]
    pub force_fx: Option<ForcedEffects>,
    #[command(flatten)]
    pub ext: ExtOptions,
    #[command(flatten)]
    pub vivify: VivifyOptions,
    #[command(flatten)]
    pub diagnostics: Diagnostics,
}

/// How the environment's textures reach the GPU: the device's features left out decide it, as on a
/// device without them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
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

#[derive(Clone, Debug)]
pub struct ForcedFx {
    pub kind: String,
    pub group: Option<i32>,
    pub value: f32,
}

#[derive(Args, Debug)]
pub struct ExtOptions {
    #[arg(long = "ext")]
    pub library: Option<String>,
    #[arg(long = "ext-setup")]
    pub setup: Option<String>,
    #[arg(long = "ext-preset")]
    pub preset: Option<String>,
    #[arg(long = "ext-no-lag")]
    pub no_lag: bool,
    #[arg(long = "ext-warmup", default_value_t = 1.0)]
    pub warmup: f64,
    #[arg(long = "ext-song-dt")]
    pub song_dt: bool,
}

#[derive(Args, Debug)]
#[cfg_attr(not(feature = "vivify"), allow(dead_code))]
pub struct VivifyOptions {
    #[arg(long = "vivify-full-layout")]
    pub full_layout: bool,
    #[arg(long = "vivify-max-textures", value_parser = u32::from_str)]
    pub max_textures: Option<u32>,
    #[arg(long = "vivify-anim-colors", value_parser = animation_colors)]
    pub anim_colors: Option<u32>,
    #[arg(long = "vivify-ambient", value_parser = ambient)]
    pub ambient: Option<Ambient>,
    #[arg(long = "vivify-mpb", value_parser = property_overrides)]
    pub mpb: Option<PropertyOverrides>,
    #[arg(long = "vivify-no-probes")]
    pub no_probes: bool,
    #[arg(long = "vivify-no-shadows")]
    pub no_shadows: bool,
    #[arg(long = "vivify-no-stencil")]
    pub no_stencil: bool,
    #[arg(long = "vivify-hide-materials", value_delimiter = ',')]
    pub hide_materials: Vec<String>,
    #[arg(long = "vivify-split", id = "vivify_split")]
    pub split: bool,
    #[arg(long = "vivify-split-nowait")]
    pub split_nowait: bool,
    #[arg(long = "no-vivify")]
    pub off: bool,
    #[arg(long = "vivify-game-version")]
    pub game_version: Option<String>,
    #[cfg(feature = "vivify")]
    #[arg(long = "vivify-harness-play", value_parser = harness_play)]
    pub harness_play: Option<(u32, u32, f32)>,
    #[cfg(feature = "vivify")]
    #[arg(long = "vivify-path-hz")]
    pub path_hz: Option<f64>,
    #[cfg(not(feature = "vivify"))]
    #[arg(long = "vivify-harness-play", hide = true)]
    _ignored_harness_play: Option<String>,
    #[cfg(not(feature = "vivify"))]
    #[arg(long = "vivify-path-hz", hide = true)]
    _ignored_path_hz: Option<String>,
    #[arg(long = "vivify-shaders")]
    pub shaders: Option<String>,
    #[arg(long = "vivify-prime-all")]
    pub prime_all: bool,
    #[arg(long = "vivify-ab")]
    pub ab: bool,
    #[arg(long = "vivify-no-game-seeds")]
    pub no_game_seeds: bool,
    #[arg(long = "vivify-no-audio-dump")]
    pub no_audio_dump: bool,
    #[arg(long = "vivify-audio-ours")]
    pub audio_ours: bool,
    #[arg(long)]
    pub audio_link_cmp: bool,
    #[arg(long)]
    pub audio_link_reversed: bool,
    #[arg(long)]
    pub audio_link_replay_frames: bool,
    #[arg(long)]
    pub audio_link_dump: bool,
    #[arg(long = "vivify-no-collisions", id = "vivify_no_collisions")]
    pub no_collisions: bool,
    #[arg(long = "vivify-no-history")]
    pub no_history: bool,
    #[arg(long = "vivify-dump-before")]
    pub dump_before: Option<String>,
    #[arg(long = "vivify-particle-states", id = "vivify_particle_states")]
    pub particle_states: Option<String>,
    #[arg(long = "vivify-frame")]
    pub frame_report: bool,
    #[arg(long = "vivify-digest")]
    pub digest: bool,
    #[arg(long = "vivify-cost")]
    pub cost: bool,
    #[arg(long = "vivify-probe-dump")]
    pub probe_dump: Option<String>,
    #[arg(long = "vivify-dump-rt")]
    pub dump_render_textures: Option<String>,
    #[arg(long = "vivify-dump-rt-raw")]
    pub dump_render_textures_raw: Option<String>,
    #[arg(long = "vivify-uniforms")]
    pub uniforms: Option<String>,
}

#[derive(Args, Debug)]
pub struct Diagnostics {
    #[arg(long)]
    pub fx: bool,
    #[arg(long)]
    pub fx_scan: Option<String>,
    #[arg(long)]
    pub debris_scan: bool,
    #[arg(long)]
    pub sparkles_scan: bool,
    #[arg(long)]
    pub sparkles_pairs: bool,
    #[arg(long)]
    pub track_sweep: Option<f64>,
    #[arg(long)]
    pub chroma: bool,
    #[arg(long)]
    pub spectrum: bool,
    #[arg(long)]
    pub particles: bool,
    #[arg(long)]
    pub particle_states: Option<String>,
    #[arg(long, value_parser = render_bench)]
    pub render_bench: Option<usize>,
    #[arg(long)]
    pub fire: bool,
    #[arg(long)]
    pub debris: bool,
    #[arg(long)]
    pub tiles: bool,
    #[arg(long)]
    pub arcs: bool,
    #[arg(long)]
    pub walls: bool,
    #[arg(long)]
    pub transforms: bool,
    #[arg(long)]
    pub time_tracks: bool,
    #[arg(long)]
    pub mirror: bool,
    #[arg(long)]
    pub tubes: bool,
    #[arg(long = "coll")]
    pub collisions: bool,
    #[arg(long = "refl")]
    pub reflections: bool,
    #[arg(long)]
    pub tube_name: Option<String>,
    #[arg(long)]
    pub units: Option<String>,
    #[arg(long)]
    pub node: Option<String>,
    #[arg(long)]
    pub ids: bool,
    #[arg(long, value_delimiter = ',')]
    pub split: Option<Vec<String>>,
    #[arg(long)]
    pub dump_fog: bool,
    #[arg(long)]
    pub no_png: bool,
}

impl Options {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Options {
        Options::try_parse_from(args).unwrap_or_else(|error| {
            if error.use_stderr() {
                // bad arguments end the run like every other failure of the tool: a panic
                panic!("{error}");
            }
            error.exit()
        })
    }

    pub fn astc_envs(&self) -> PathBuf {
        self.astc_envs.clone().unwrap_or_else(|| {
            self.envs
                .parent()
                .unwrap_or(Path::new("."))
                .join("envs-astc")
        })
    }

    pub fn chroma(&self) -> bsr_game::ChromaSettings {
        bsr_game::ChromaSettings {
            events_disabled: self.no_chroma_events,
            environment_disabled: self.no_chroma_environment,
            note_colors_disabled: self.no_chroma_note_colors,
        }
    }
}

/// A value is the argument after its switch, whatever it starts with (`--shader-clock -1`).
fn values_as_given(arg: Arg) -> Arg {
    let takes_value = arg.get_action().takes_values();
    arg.allow_hyphen_values(takes_value)
}

fn shot_numbers(list: &str) -> Result<ShotNumbers, Infallible> {
    Ok(list.split(',').filter_map(|x| x.parse().ok()).collect())
}

fn path_map(spec: &str) -> Result<PathMap, &'static str> {
    spec.split(';')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            pair.split_once('=')
                .map(|(from, to)| (from.to_string(), to.to_string()))
                .ok_or("<from>=<to>[;...]")
        })
        .collect()
}

fn arc_intensity(visibility: &str) -> Result<f32, &'static str> {
    match visibility {
        "none" => Ok(0.0),
        "low" => Ok(0.5),
        "standard" => Ok(1.0),
        "high" => Ok(1.5),
        _ => Err("none|low|standard|high"),
    }
}

fn anti_aliasing(level: &str) -> Result<u32, &'static str> {
    match level.parse() {
        Ok(level @ (0 | 4)) => Ok(level),
        _ => Err("0|4"),
    }
}

fn mirror_quality(quality: &str) -> Result<u32, &'static str> {
    match quality {
        "off" => Ok(0),
        "medium" => Ok(1),
        "high" => Ok(2),
        _ => Err("off|medium|high"),
    }
}

fn side_view_index(name: &str) -> Result<usize, &'static str> {
    match name {
        "back" => Ok(0),
        "right" => Ok(1),
        "top" => Ok(2),
        _ => Err("back|right|top"),
    }
}

fn side_view(name: &str) -> Result<(usize, SideView), &'static str> {
    let index = side_view_index(name)?;
    let defaults = [SideView::BACK, SideView::RIGHT, SideView::TOP][index];
    Ok((
        index,
        SideView {
            enabled: true,
            ..defaults
        },
    ))
}

fn node_position(spec: &str) -> Result<(String, Vec<f32>), &'static str> {
    let (name, position) = spec.split_once('=').ok_or("<name>=x,y,z")?;
    let position = position
        .split(',')
        .map(|x| x.parse().map_err(|_| "<name>=x,y,z"))
        .collect::<Result<_, _>>()?;
    Ok((name.to_string(), position))
}

fn forced_effects(list: &str) -> Result<ForcedEffects, ParseFloatError> {
    let mut effects = Vec::new();
    for spec in list.split(',') {
        let Some((kind, value)) = spec.split_once('=') else {
            continue;
        };
        let value = value.parse()?;
        let (kind, group) = kind
            .split_once('@')
            .map_or((kind, None), |(kind, group)| (kind, group.parse().ok()));
        effects.push(ForcedFx {
            kind: kind.to_string(),
            group,
            value,
        });
    }
    Ok(effects)
}

fn render_bench(frames: &str) -> Result<usize, ParseIntError> {
    Ok(frames.parse::<usize>()?.max(1))
}

fn animation_colors(mode: &str) -> Result<u32, Infallible> {
    Ok(match mode {
        "raw" => 1,
        "hdr" => 2,
        "nonhdr" => 3,
        _ => 0,
    })
}

fn ambient(rgb: &str) -> Result<Ambient, Infallible> {
    let channels: Vec<f32> = rgb.split(',').filter_map(|x| x.parse().ok()).collect();
    Ok(channels.try_into().ok())
}

fn property_overrides(list: &str) -> Result<PropertyOverrides, Infallible> {
    Ok(list
        .split(';')
        .filter_map(|entry| {
            let (name, values) = entry.split_once('=')?;
            let mut vector = [0.0f32; 4];
            for (k, x) in values.split(',').take(4).enumerate() {
                vector[k] = x.parse().ok()?;
            }
            Some((name.to_string(), vector))
        })
        .collect())
}

/// The pcref harness plays between freezes in its desktop window; Vivify sizes its declared
/// textures from the first frame's source.
#[cfg(feature = "vivify")]
fn harness_play(spec: &str) -> Result<(u32, u32, f32), Box<dyn std::error::Error + Send + Sync>> {
    let (size, fov) = spec.split_once(':').unwrap_or((spec, "90"));
    let (width, height) = size.split_once('x').ok_or("WxH[:fov]")?;
    Ok((width.parse()?, height.parse()?, fov.parse()?))
}
