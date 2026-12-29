use std::path::PathBuf;

use bsr_shell_core::json::Json;
use clap::Parser;

use crate::audio::OutputKind;
use crate::integration::file_associations::AssociationCommand;
use crate::render::VideoCodec;

#[derive(Parser)]
#[command(
    no_binary_name = true,
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true
)]
pub(super) struct Switches {
    #[arg(long)]
    pub(super) offscreen: bool,
    #[arg(long)]
    pub(super) hidden: bool,
    #[arg(long, overrides_with = "no_activate")]
    pub(super) activate: bool,
    #[arg(long, overrides_with = "activate")]
    pub(super) no_activate: bool,
    #[arg(long)]
    pub(super) vulkan: bool,
    #[arg(long)]
    pub(super) dxc: Option<String>,
    #[arg(long)]
    pub(super) fxc: bool,
    #[arg(long)]
    pub(super) default_limits: bool,
    #[arg(long)]
    pub(super) dump_settings: bool,
    #[arg(long)]
    pub(super) read_swapchain: bool,
    #[arg(long)]
    pub(super) no_ui: bool,
    #[arg(long)]
    pub(super) media_controls: bool,
    #[arg(long)]
    pub(super) no_park: bool,
    #[arg(long)]
    pub(super) no_indirect_draws: bool,
    #[arg(long, value_parser = parse_vsync)]
    pub(super) vsync: Option<bool>,
    #[arg(long, value_parser = parse_present_mode)]
    pub(super) present_mode: Option<wgpu::PresentMode>,
    #[arg(long, value_parser = parse_lose_device_at)]
    pub(super) lose_device_at: Option<f64>,
    #[arg(long)]
    pub(super) media_readback: Option<String>,
    #[arg(long)]
    pub(super) no_glass: bool,
    #[arg(long)]
    pub(super) glass_bench: bool,
    #[arg(long)]
    pub(super) startup_profile: bool,
    #[arg(long)]
    pub(super) shot_hud: bool,
    #[arg(long)]
    pub(super) shot_trails: bool,
    #[arg(long)]
    pub(super) play: bool,
    #[arg(long)]
    pub(super) no_save: bool,
    #[arg(long)]
    pub(super) game_settings: bool,
    #[arg(long)]
    pub(super) pass_through: bool,
    #[arg(long, value_parser = parse_window_pos)]
    pub(super) window_pos: Option<(i32, i32)>,
    #[arg(long, value_parser = parse_size)]
    pub(super) size: Option<(u32, u32)>,
    #[arg(long, value_parser = parse_audio)]
    pub(super) audio: Option<OutputKind>,
    #[arg(long)]
    pub(super) mix_out: Option<PathBuf>,
    #[arg(long)]
    pub(super) render: Option<String>,
    #[arg(long, value_parser = parse_render_fps)]
    pub(super) render_fps: Option<u32>,
    #[arg(long, value_parser = parse_render_bitrate)]
    pub(super) render_bitrate: Option<u32>,
    #[arg(long, value_parser = parse_render_codec)]
    pub(super) render_codec: Option<VideoCodec>,
    #[arg(long, value_parser = parse_clip)]
    pub(super) clip: Option<(f64, f64)>,
    #[arg(long, value_parser = parse_crop)]
    pub(super) crop: Option<[f64; 4]>,
    #[arg(long, value_parser = parse_clip_size)]
    pub(super) clip_size: Option<(u32, u32)>,
    #[arg(long, value_parser = parse_master)]
    pub(super) master: Option<f32>,
    #[arg(long = "t", value_parser = parse_held)]
    pub(super) held: Option<f64>,
    #[arg(long = "set", value_parser = parse_setting)]
    pub(super) settings_layer: Vec<(String, Json)>,
    #[arg(long)]
    pub(super) poses: Option<String>,
    #[arg(long, value_parser = parse_fov)]
    pub(super) fov: Option<f64>,
    #[arg(long, value_parser = parse_settle)]
    pub(super) settle: Option<u32>,
    #[arg(long)]
    pub(super) out: Option<String>,
    #[arg(long, value_parser = parse_timed_entries)]
    pub(super) script: Option<TimedEntries>,
    #[arg(long, value_parser = parse_timed_entries)]
    pub(super) ui_script: Option<TimedEntries>,
    #[arg(long)]
    pub(super) ui_rects: Option<PathBuf>,
    #[arg(long, value_parser = parse_exit_after)]
    pub(super) exit_after: Option<f64>,
    #[arg(long)]
    pub(super) clock_log: Option<PathBuf>,
    #[arg(long)]
    pub(super) song_dump: Option<PathBuf>,
    #[arg(long, value_parser = parse_bench)]
    pub(super) bench: Option<f64>,
    #[arg(long, value_parser = parse_bench_end)]
    pub(super) bench_end: Option<f64>,
    #[arg(long)]
    pub(super) report: Option<String>,
    #[arg(long)]
    pub(super) data_dir: Option<PathBuf>,
    #[arg(long)]
    pub(super) cache_dir: Option<PathBuf>,
    #[arg(long)]
    pub(super) cache_cap_mb: Option<String>,
    #[arg(long)]
    pub(super) cache_evict_dry: bool,
    #[arg(long, value_parser = parse_cache_evict_at)]
    pub(super) cache_evict_at: Option<f64>,
    #[arg(long)]
    pub(super) env_shot_first: bool,
    #[arg(long)]
    pub(super) settings: Option<PathBuf>,
    #[arg(long)]
    pub(super) offline: Vec<String>,
    #[arg(long)]
    pub(super) fail_once: Vec<String>,
    #[arg(long, value_parser = parse_net_throttle)]
    pub(super) net_throttle_mbps: Option<f64>,
    #[arg(long)]
    pub(super) no_range_seek: bool,
    #[arg(long)]
    pub(super) hold_request: Vec<String>,
    #[arg(long)]
    pub(super) video_bgra: bool,
    #[arg(long)]
    pub(super) dialog_proof: Option<String>,
    #[arg(long)]
    pub(super) url_proof: bool,
    #[arg(long)]
    pub(super) map: Option<String>,
    #[arg(long)]
    pub(super) bsor: Option<String>,
    #[arg(long)]
    pub(super) folder: Option<PathBuf>,
    #[arg(long)]
    pub(super) maps_folder: Option<PathBuf>,
    #[arg(long)]
    pub(super) reesabers_module: Option<PathBuf>,
    #[arg(long)]
    pub(super) reesabers_api: Option<String>,
    #[arg(long, value_parser = parse_panic_at)]
    pub(super) panic_at: Option<f64>,
    #[arg(long, overrides_with_all = ["unregister", "assoc_state"])]
    pub(super) register: bool,
    #[arg(long, overrides_with_all = ["register", "assoc_state"])]
    pub(super) unregister: bool,
    #[arg(long, overrides_with_all = ["register", "unregister"])]
    pub(super) assoc_state: bool,
    #[arg(long)]
    pub(super) assoc_card: bool,
    #[arg(long)]
    pub(super) new_instance: bool,
    #[arg(long)]
    pub(super) instance_name: Option<String>,
}

impl Switches {
    /// The switches that make a run automated: the null device and no activation by default.
    pub(super) fn automated(&self) -> bool {
        self.offscreen
            || self.hidden
            || self.held.is_some()
            || self.poses.is_some()
            || self.out.is_some()
            || self.script.is_some()
            || self.ui_script.is_some()
            || self.ui_rects.is_some()
            || self.exit_after.is_some()
            || self.report.is_some()
            || self.bench.is_some()
            || self.mix_out.is_some()
            || self.render.is_some()
            || self.clock_log.is_some()
            || self.dump_settings
    }

    pub(super) fn activate(&self) -> Option<bool> {
        if self.activate {
            Some(true)
        } else if self.no_activate {
            Some(false)
        } else {
            None
        }
    }

    pub(super) fn assoc_command(&self) -> Option<AssociationCommand> {
        if self.register {
            Some(AssociationCommand::Register)
        } else if self.unregister {
            Some(AssociationCommand::Unregister)
        } else if self.assoc_state {
            Some(AssociationCommand::State)
        } else {
            None
        }
    }
}

/// `<seconds>=<action>` entries, sorted by time.
#[derive(Clone)]
pub(super) struct TimedEntries(pub(super) Vec<(f64, String)>);

pub(super) fn parse_timed_entries(text: &str) -> Result<TimedEntries, String> {
    let mut entries = Vec::new();
    for entry in text.split(';').filter(|e| !e.trim().is_empty()) {
        let (seconds, action) = entry
            .split_once('=')
            .ok_or("a script entry: <seconds>=<action>")?;
        entries.push((
            seconds.trim().parse::<f64>().map_err(|_| "a script time")?,
            action.trim().to_owned(),
        ));
    }
    entries.sort_by(|x, y| x.0.total_cmp(&y.0));
    Ok(TimedEntries(entries))
}

fn parse_vsync(value: &str) -> Result<bool, String> {
    match value {
        "on" => Ok(true),
        "off" => Ok(false),
        other => Err(format!("--vsync {other}: on or off")),
    }
}

fn parse_present_mode(value: &str) -> Result<wgpu::PresentMode, String> {
    match value {
        "fifo" => Ok(wgpu::PresentMode::Fifo),
        "mailbox" => Ok(wgpu::PresentMode::Mailbox),
        "immediate" => Ok(wgpu::PresentMode::Immediate),
        other => Err(format!(
            "--present-mode {other}: fifo, mailbox or immediate"
        )),
    }
}

fn parse_audio(value: &str) -> Result<OutputKind, String> {
    match value {
        "null" => Ok(OutputKind::Null),
        "device" => Ok(OutputKind::Device),
        other => Err(format!("--audio {other}: null or device")),
    }
}

fn parse_pair<T: std::str::FromStr>(
    value: &str,
    separator: char,
    shape_error: &'static str,
    number_error: &'static str,
) -> Result<(T, T), &'static str> {
    let (first, second) = value.split_once(separator).ok_or(shape_error)?;
    Ok((
        first.parse().map_err(|_| number_error)?,
        second.parse().map_err(|_| number_error)?,
    ))
}

fn parse_window_pos(value: &str) -> Result<(i32, i32), &'static str> {
    parse_pair(value, ',', "--window-pos X,Y", "--window-pos")
}

fn parse_size(value: &str) -> Result<(u32, u32), &'static str> {
    parse_pair(value, 'x', "--size WxH", "--size")
}

/// Song seconds.
fn parse_clip(value: &str) -> Result<(f64, f64), &'static str> {
    let (from, until): (f64, f64) = parse_pair(value, ',', "--clip FROM,UNTIL", "--clip")?;
    if from >= 0.0 && until > from && until.is_finite() {
        Ok((from, until))
    } else {
        Err("--clip: 0 <= FROM < UNTIL")
    }
}

/// Fractions of the view's width and height.
fn parse_crop(value: &str) -> Result<[f64; 4], &'static str> {
    const ERROR: &str = "--crop X0,Y0,X1,Y1: fractions of the view, X0 < X1, Y0 < Y1";
    let numbers = value
        .split(',')
        .map(|n| n.trim().parse::<f64>().map_err(|_| ERROR))
        .collect::<Result<Vec<_>, _>>()?;
    let [x0, y0, x1, y1] = numbers[..] else {
        return Err(ERROR);
    };
    if (0.0..x1).contains(&x0) && x1 <= 1.0 && (0.0..y1).contains(&y0) && y1 <= 1.0 {
        Ok([x0, y0, x1, y1])
    } else {
        Err(ERROR)
    }
}

/// A GIF's sides are 16-bit (a WebP's writer refuses sides over 16383).
fn parse_clip_size(value: &str) -> Result<(u32, u32), &'static str> {
    let (width, height) = parse_pair(value, 'x', "--clip-size WxH", "--clip-size")?;
    let side = 1..=u16::MAX as u32;
    if side.contains(&width) && side.contains(&height) {
        Ok((width, height))
    } else {
        Err("--clip-size: 1-65535 a side")
    }
}

fn parse_setting(value: &str) -> Result<(String, Json), &'static str> {
    let (key, json) = value.split_once('=').ok_or("--set key=<json>")?;
    Ok((
        key.to_owned(),
        bsr_shell_core::json::parse(json).unwrap_or_else(|_| Json::str(json)),
    ))
}

fn parse_number<T: std::str::FromStr>(value: &str, error: &'static str) -> Result<T, &'static str> {
    value.parse().map_err(|_| error)
}

fn parse_lose_device_at(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--lose-device-at: seconds")
}

fn parse_master(value: &str) -> Result<f32, &'static str> {
    parse_number(value, "--master")
}

fn parse_held(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--t")
}

fn parse_fov(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--fov")
}

fn parse_settle(value: &str) -> Result<u32, &'static str> {
    parse_number(value, "--settle")
}

fn parse_exit_after(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--exit-after")
}

fn parse_bench(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--bench")
}

fn parse_bench_end(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--bench-end")
}

fn parse_cache_evict_at(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--cache-evict-at: seconds")
}

fn parse_net_throttle(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--net-throttle-mbps: a number")
}

fn parse_panic_at(value: &str) -> Result<f64, &'static str> {
    parse_number(value, "--panic-at")
}

fn parse_render_fps(value: &str) -> Result<u32, &'static str> {
    parse_number(value, "--render-fps")
        .ok()
        .filter(|fps| (1..=240).contains(fps))
        .ok_or("--render-fps: 1-240")
}

/// kbps.
fn parse_render_bitrate(value: &str) -> Result<u32, &'static str> {
    parse_number::<u32>(value, "--render-bitrate")
        .ok()
        .filter(|kbps| (100..=1_000_000).contains(kbps))
        .map(|kbps| kbps * 1000)
        .ok_or("--render-bitrate: 100-1000000 kbps")
}

fn parse_render_codec(value: &str) -> Result<VideoCodec, &'static str> {
    VideoCodec::of_id(value).ok_or("--render-codec: h264, hevc or av1")
}
