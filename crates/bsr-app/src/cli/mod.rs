mod arguments;
mod page_query;
mod render;
mod switches;

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use clap::Parser;

use self::arguments::Arguments;
use self::page_query::PageInput;
use self::switches::Switches;
use crate::app::Options;
use crate::integration::file_associations::AssociationCommand;
use crate::integration::requests::Request;
use crate::render::RenderSpec;

pub(crate) struct Launch {
    pub(crate) opts: Options,
    pub(crate) offscreen: bool,
    pub(crate) hidden: bool,
    pub(crate) activate: Option<bool>,
    pub(crate) size: (u32, u32),
    /// The window's outer top-left, physical px.
    pub(crate) window_position: Option<(i32, i32)>,
    pub(crate) vulkan: bool,
    /// D3D12 through DXC (this dxcompiler.dll) instead of FXC.
    pub(crate) dxc: Option<String>,
    pub(crate) default_limits: bool,
    pub(crate) dump_settings: bool,
    pub(crate) read_swapchain: bool,
    pub(crate) no_ui: bool,
    /// Actions at seconds since the window opened.
    pub(crate) ui_script: Vec<(f64, String)>,
    pub(crate) ui_rects: Option<PathBuf>,
    pub(crate) automated: bool,
    pub(crate) media_controls: bool,
    /// Seconds since the window opened at which the media controls' info is read back.
    pub(crate) media_readback: Vec<f64>,
    /// An occluded window's loop stays unpaced.
    pub(crate) no_park: bool,
    /// Seconds since the window opened.
    pub(crate) lose_device_at: Option<f64>,
    /// Used when the surface offers it.
    pub(crate) present_mode: Option<wgpu::PresentMode>,
    /// `--url`, `--open` or a bare link / playlist file: forwarded to the running app or opened by this one.
    pub(crate) requests: Vec<Request>,
    pub(crate) initial_files: Vec<PathBuf>,
    /// `default`: the real single instance; another name keeps test runs apart from a real app.
    pub(crate) instance_name: Option<String>,
    /// Never forwards nor listens.
    pub(crate) new_instance: bool,
    pub(crate) forwardable: bool,
    pub(crate) assoc_command: Option<AssociationCommand>,
    /// The engine as on a device without GPU-written draw arguments (the iOS simulator), for like-for-like frames.
    pub(crate) no_indirect_draws: bool,
    /// `--render <file.mp4>`: the replay into a video (offscreen), then the process ends.
    pub(crate) render: Option<RenderSpec>,
}

pub(crate) fn parse() -> Result<Launch, String> {
    let arguments = Arguments::split(std::env::args().skip(1));
    let mut switches =
        Switches::try_parse_from(arguments.switches.iter()).map_err(|e| switch_error(&e))?;
    if let Some(error) = arguments.incomplete {
        return Err(error);
    }
    render::check_switches(&switches)?;
    set_process_switches(&switches);
    let page = PageInput {
        text: arguments.text,
        parameters: arguments.page_parameters,
        map: switches.map.take(),
        bsor: switches.bsor.take(),
        folder: switches.folder.take(),
        pass_through: switches.pass_through,
    };
    let mut launch = Launch::from_switches(&switches);
    if let Some(link) = arguments.link {
        launch.requests.push(Request::Url(link));
    }
    if let Some(opened) = arguments.opened {
        launch.add_opened(opened);
    }
    page_query::apply(&mut launch, page)?;
    if launch.render.is_some() {
        launch.render_query()?;
    }
    Ok(launch)
}

/// Every error comes from a value parser, whose own text is the message.
fn switch_error(error: &clap::Error) -> String {
    std::error::Error::source(error).map_or_else(|| error.to_string(), |source| source.to_string())
}

fn set_process_switches(switches: &Switches) {
    if switches.no_glass {
        crate::ui::glass::DISABLED.store(true, Ordering::Relaxed);
    }
    if switches.glass_bench {
        crate::ui::glass::BENCH.store(true, Ordering::Relaxed);
    }
    if switches.video_bgra {
        crate::video::FORCE_BGRA.store(true, Ordering::Relaxed);
    }
    if switches.url_proof {
        crate::app::URL_PROOF.store(true, Ordering::Relaxed);
    }
    if let Some(answers) = &switches.dialog_proof {
        if let Ok(mut proof) = crate::platform::DIALOG_PROOF.lock() {
            *proof = Some(dialog_answers(answers));
        }
    }
}

/// The file dialogs answered in turn without showing them: '|' between dialogs, ';' between paths, `cancel`: none.
fn dialog_answers(text: &str) -> std::collections::VecDeque<Vec<PathBuf>> {
    text.split('|')
        .map(|answer| {
            if answer.trim() == "cancel" {
                Vec::new()
            } else {
                answer
                    .split(';')
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
                    .collect()
            }
        })
        .collect()
}

/// `x,y,z,yaw,pitch/...`; a missing or unreadable number is 0, a missing y 1.7.
fn poses(text: &str) -> Vec<[f64; 5]> {
    text.split('/')
        .map(|pose| {
            let v: Vec<f64> = pose
                .split(',')
                .map(|x| x.trim().parse().unwrap_or(0.0))
                .collect();
            [
                v.first().copied().unwrap_or(0.0),
                v.get(1).copied().unwrap_or(1.7),
                v.get(2).copied().unwrap_or(0.0),
                v.get(3).copied().unwrap_or(0.0),
                v.get(4).copied().unwrap_or(0.0),
            ]
        })
        .collect()
}

/// `~/...` under $HOME: an iOS app's container, which the launching script can't know.
pub(crate) fn home_path(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    }
}

impl Launch {
    fn from_switches(switches: &Switches) -> Launch {
        let opts = Options {
            master: switches.master.unwrap_or(1.0),
            fov: switches.fov.unwrap_or(60.0),
            settle: switches.settle.unwrap_or(90),
            vsync: switches.vsync,
            startup_profile: switches.startup_profile,
            shot_hud: switches.shot_hud,
            shot_trails: switches.shot_trails,
            play: switches.play,
            no_save: switches.no_save,
            game_settings: switches.game_settings,
            audio: switches.audio.clone(),
            mix_out: switches.mix_out.clone(),
            held: switches.held,
            set: switches.settings_layer.clone(),
            poses: switches.poses.as_deref().map(poses).unwrap_or_default(),
            out: switches.out.as_deref().map(home_path),
            script: switches.script.clone().map(|s| s.0).unwrap_or_default(),
            exit_after: switches.exit_after,
            clock_log: switches.clock_log.clone(),
            song_dump: switches.song_dump.clone(),
            bench: switches.bench,
            bench_end: switches.bench_end,
            report: switches.report.as_deref().map(home_path),
            data_dir: switches.data_dir.clone(),
            cache_dir: switches.cache_dir.clone(),
            cache_cap_mb: switches
                .cache_cap_mb
                .as_deref()
                .and_then(|v| v.parse().ok()),
            cache_dry: switches.cache_evict_dry,
            cache_evict_at: switches.cache_evict_at,
            env_shot_first: switches.env_shot_first,
            settings_file: switches.settings.clone(),
            offline: switches.offline.clone(),
            fail_once: switches.fail_once.clone(),
            net_throttle_mbps: switches.net_throttle_mbps.unwrap_or_default(),
            no_range_seek: switches.no_range_seek,
            hold_request: switches.hold_request.clone(),
            maps_folder: switches.maps_folder.clone(),
            reesabers_module: switches.reesabers_module.clone(),
            reesabers_api: switches.reesabers_api.clone(),
            panic_at: switches.panic_at,
            assoc_card: switches.assoc_card,
            ..Options::default()
        };
        let mut launch = Launch {
            opts,
            offscreen: switches.offscreen,
            hidden: switches.hidden,
            activate: switches.activate(),
            size: switches.size.unwrap_or((1280, 720)),
            window_position: switches.window_pos,
            vulkan: switches.vulkan,
            dxc: crate::gpu::dxc_path(switches.dxc.as_deref(), switches.fxc),
            default_limits: switches.default_limits,
            dump_settings: switches.dump_settings,
            read_swapchain: switches.read_swapchain,
            no_ui: switches.no_ui,
            ui_script: switches.ui_script.clone().map(|s| s.0).unwrap_or_default(),
            ui_rects: switches.ui_rects.clone(),
            automated: switches.automated(),
            media_controls: switches.media_controls,
            media_readback: switches
                .media_readback
                .as_deref()
                .map(|text| {
                    text.split(',')
                        .filter_map(|s| s.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default(),
            no_park: switches.no_park,
            lose_device_at: switches.lose_device_at,
            present_mode: switches.present_mode,
            requests: Vec::new(),
            initial_files: Vec::new(),
            instance_name: switches.instance_name.clone(),
            new_instance: switches.new_instance,
            forwardable: false,
            assoc_command: switches.assoc_command(),
            no_indirect_draws: switches.no_indirect_draws,
            render: None,
        };
        if let Some(out) = &switches.render {
            launch.set_render(home_path(out), switches);
        }
        launch
    }

    /// The file types' command: every argument after `--open` is a file (or a link: Linux's %U).
    fn add_opened(&mut self, opened: Vec<String>) {
        let mut files = Vec::new();
        for argument in opened {
            if crate::integration::deeplink::is_link(&argument) {
                self.requests.push(Request::Url(argument));
            } else if let Some(path) = crate::integration::requests::local_path(&argument) {
                files.push(path);
            } else {
                eprintln!("--open {argument}: neither a file nor a link");
            }
        }
        if !files.is_empty() {
            self.initial_files.extend(files.iter().cloned());
            self.requests.push(Request::Files(files));
        }
    }
}
