//! bsr-app: the page's player in a native window (or offscreen), opened from the command line or the UI's open box.
//!   bsr-app "?scoreId=35116810&time=60000"      a page query (or scoreId=..., a score page / .bsor / BeatSaver /
//!   bsr-app https://replay.beatleader.xyz/?scoreId=1   leaderboard link, a map key or hash, a local .bsor / .zip /
//!   bsr-app D:\maps\MyMap                          map folder)
//!   --map <zip> --bsor <file>   --folder <dir> [--difficulty D --mode M] [--pass-through]
//! Switches: --offscreen | --hidden | --activate | --no-activate, --size WxH, --audio null|device, --mix-out <wav>,
//! --master <gain>, --play, --t <held s> (the game's view, as ?t=), --game-settings, --set key=<json>, --poses
//! "x,y,z,yaw,pitch/..." --fov 60 --settle 90 --out <prefix> (held shots, then exit), --script "<wall s>=<action>;...",
//! --ui-script "<s since the window>=<action>;...", --no-ui, --exit-after <s>, --report <json>, --data-dir <web>,
//! --cache-dir <dir>, --settings <file>, --offline <host>, --vulkan, --dxc <dll> (default: a dxcompiler.dll beside the
//! exe) | --fxc, --default-limits, --dump-settings, --read-swapchain, --window-pos X,Y, --env-shot-first,
//! --hold-request <url part>, --cache-evict-at <s>.
//! Automated runs (--offscreen, --hidden, --t, --poses, --script, --ui-script, --exit-after, --report, --bench,
//! --mix-out) open without activation and play on the null device unless --audio device / --activate say otherwise.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Every printed line also goes to the log file: these shadow std's println! / eprintln! in the modules declared below.
macro_rules! println {
    () => {
        $crate::applog::line(false, format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::applog::line(false, format_args!($($arg)*))
    };
}

macro_rules! eprintln {
    () => {
        $crate::applog::line(true, format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::applog::line(true, format_args!($($arg)*))
    };
}

mod app;
mod applog;
// iOS registers file types and the scheme by Info.plist and runs one process.
#[cfg_attr(target_os = "ios", allow(dead_code))]
mod assoc;
mod audio;
mod customlevels;
mod data;
mod gpu;
mod hits;
#[cfg_attr(target_os = "ios", allow(dead_code))]
mod instance;
#[cfg(feature = "libm-math")]
mod libm_math;
mod load;
mod media;
mod mp4;
mod mymaps;
mod net;
mod overlay;
mod platform;
mod spectrum;
mod store;
mod ui;
mod video;
mod vivify;
mod watch;
mod webm;

use std::path::PathBuf;
use std::sync::Arc;

use bsr_engine::gpu::LimitsChoice;
use bsr_shell::camera::CameraParams;
use bsr_shell::json::Json;
use bsr_shell::query::{self, Params};

use app::{App, Options};
use load::{PreviewMap, Source};

#[derive(Default)]
struct Args {
    opts: Options,
    offscreen: bool,
    hidden: bool,
    activate: Option<bool>,
    size: (u32, u32),
    /// The window's outer top-left, physical px.
    pos: Option<(i32, i32)>,
    vulkan: bool,
    /// D3D12 through DXC (this dxcompiler.dll) instead of FXC.
    dxc: Option<String>,
    default_limits: bool,
    dump_settings: bool,
    read_swapchain: bool,
    no_ui: bool,
    /// Actions at seconds since the window opened.
    ui_script: Vec<(f64, String)>,
    /// The named controls' rects are written here whenever they change.
    ui_rects: Option<PathBuf>,
    /// Any automation switch: the null device and no activation by default.
    automated: bool,
    /// Media controls in automated runs on macOS / Linux / iOS, where registering takes the media keys from the
    /// user's own player.
    media_controls: bool,
    /// Seconds since the window opened at which the media controls' info is read back.
    media_readback: Vec<f64>,
    /// An occluded window's loop stays unpaced.
    no_park: bool,
    /// Device::destroy at this time.
    lose_device_at: Option<f64>,
    /// Used when the surface offers it.
    present_mode: Option<wgpu::PresentMode>,
    /// `--url`, `--open` or a bare link / playlist file: forwarded to the running app or opened by this one.
    requests: Vec<instance::Request>,
    /// Opened once the window is up.
    initial_files: Vec<PathBuf>,
    /// `default`: the real single instance; another name keeps test runs apart from a real app.
    instance_name: Option<String>,
    /// Never forwards nor listens.
    new_instance: bool,
    forwardable: bool,
    /// --register / --unregister / --assoc-state, then exit.
    assoc_cmd: Option<String>,
    /// The engine as on a device without GPU-written draw arguments (the iOS simulator), for like-for-like frames.
    no_indirect: bool,
}

/// Must run after Gpu::with_limits (which sets the gate from the adapter) and before any environment loads.
fn apply_no_indirect(args: &Args) {
    if args.no_indirect {
        bsr_engine::gpu::INDIRECT_DRAWS.store(false, std::sync::atomic::Ordering::Relaxed);
        println!(
            "{}",
            serde_json::json!({"event": "noIndirectDraws", "indirectDraws": false})
        );
    }
}

/// Windows: the scheme's command is `"<exe>" --url "%1"`, and quotes or a trailing backslash in a link would split %1
/// into several arguments, so the link is everything after the first `--url` token of the raw command line, one pair
/// of quotes stripped.
#[cfg_attr(not(windows), allow(dead_code))]
fn url_after_marker(cmdline: &str) -> Option<String> {
    let s = cmdline.trim_start();
    // Skip the program's name: quoted, else up to the first blank.
    let rest = if let Some(q) = s.strip_prefix('"') {
        q.find('"').map_or("", |i| &q[i + 1..])
    } else {
        s.find([' ', '\t']).map_or("", |i| &s[i..])
    };
    let mut from = 0;
    while let Some(i) = rest[from..].find("--url") {
        let at = from + i;
        let before_blank = at == 0 || rest[..at].ends_with([' ', '\t']);
        let after = &rest[at + "--url".len()..];
        if before_blank && after.starts_with([' ', '\t']) {
            let v = after.trim();
            let v = v
                .strip_prefix('"')
                .map(|x| x.strip_suffix('"').unwrap_or(x))
                .unwrap_or(v);
            return (!v.is_empty()).then(|| v.to_owned());
        }
        from = at + "--url".len();
    }
    None
}

#[cfg(test)]
mod url_marker_tests {
    use super::url_after_marker as u;

    #[test]
    fn the_raw_link() {
        assert_eq!(
            u(r#""C:\Apps\BeatLeader Replays.exe" --url "beatleader-replays://open?scoreId=1""#)
                .as_deref(),
            Some("beatleader-replays://open?scoreId=1")
        );
        assert_eq!(
            u(r#"C:\a\bsr-app.exe --url beatleader-replays://open?scoreId=1"#).as_deref(),
            Some("beatleader-replays://open?scoreId=1")
        );
        assert_eq!(u(r#""C:\x --url y\app.exe" --instance-name p --url "beatleader-replays://open?a=1" --set x"#).as_deref(), Some(r#"beatleader-replays://open?a=1" --set x"#), "the rest is the link's (refused by the whitelist: a quote)");
        assert_eq!(
            u(r#""C:\a.exe" --url "beatleader-replays://open?x=a\"" "#).as_deref(),
            Some(r#"beatleader-replays://open?x=a\""#)
        );
        assert_eq!(u(r#""C:\a.exe" --urlx y"#), None);
        assert_eq!(u(r#""C:\a.exe" --url"#), None);
        assert_eq!(u(r#""C:\a.exe" --open "C:\r.bsor""#), None);
    }
}

/// `~/...` under $HOME: an iOS app's container, which the launching script can't know.
fn home_path(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(p),
    }
}

fn script_entries(text: &str) -> Result<Vec<(f64, String)>, String> {
    let mut out = Vec::new();
    for entry in text.split(';').filter(|e| !e.trim().is_empty()) {
        let (w, action) = entry
            .split_once('=')
            .ok_or("a script entry: <seconds>=<action>")?;
        out.push((
            w.trim().parse::<f64>().map_err(|_| "a script time")?,
            action.trim().to_owned(),
        ));
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    Ok(out)
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        size: (1280, 720),
        ..Args::default()
    };
    a.opts.master = 1.0;
    a.opts.fov = 60.0;
    a.opts.settle = 90;
    let mut it = std::env::args().skip(1);
    let mut params = Params::default();
    let mut text: Option<String> = None;
    let (mut map, mut bsor, mut folder) = (None, None, None);
    let mut extra: Vec<(String, String)> = Vec::new();
    let mut pass_through = false;
    let mut fxc = false;
    while let Some(arg) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{arg} needs a value"));
        let automation = matches!(
            arg.as_str(),
            "--offscreen"
                | "--hidden"
                | "--t"
                | "--poses"
                | "--out"
                | "--script"
                | "--ui-script"
                | "--ui-rects"
                | "--exit-after"
                | "--report"
                | "--bench"
                | "--mix-out"
                | "--clock-log"
                | "--dump-settings"
        );
        a.automated |= automation;
        match arg.as_str() {
            "--offscreen" => a.offscreen = true,
            "--hidden" => a.hidden = true,
            "--activate" => a.activate = Some(true),
            "--no-activate" => a.activate = Some(false),
            "--vulkan" => a.vulkan = true,
            "--dxc" => a.dxc = Some(val()?),
            "--fxc" => fxc = true,
            "--default-limits" => a.default_limits = true,
            "--dump-settings" => a.dump_settings = true,
            "--read-swapchain" => a.read_swapchain = true,
            "--no-ui" => a.no_ui = true,
            "--media-controls" => a.media_controls = true,
            "--no-park" => a.no_park = true,
            "--no-indirect-draws" => a.no_indirect = true,
            // Some launchers pass on their own end-of-options marker.
            "--" => {}
            "--vsync" => {
                a.opts.vsync = Some(match val()?.as_str() {
                    "on" => true,
                    "off" => false,
                    o => return Err(format!("--vsync {o}: on or off")),
                })
            }
            "--present-mode" => {
                a.present_mode = Some(match val()?.as_str() {
                    "fifo" => wgpu::PresentMode::Fifo,
                    "mailbox" => wgpu::PresentMode::Mailbox,
                    "immediate" => wgpu::PresentMode::Immediate,
                    o => return Err(format!("--present-mode {o}: fifo, mailbox or immediate")),
                })
            }
            "--lose-device-at" => {
                a.lose_device_at = Some(val()?.parse().map_err(|_| "--lose-device-at: seconds")?)
            }
            "--media-readback" => {
                a.media_readback = val()?
                    .split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .collect()
            }
            "--no-glass" => ui::glass::DISABLED.store(true, std::sync::atomic::Ordering::Relaxed),
            "--glass-bench" => ui::glass::BENCH.store(true, std::sync::atomic::Ordering::Relaxed),
            "--startup-profile" => a.opts.startup_profile = true,
            "--shot-hud" => a.opts.shot_hud = true,
            "--play" => a.opts.play = true,
            "--no-save" => a.opts.no_save = true,
            "--game-settings" => a.opts.game_settings = true,
            "--pass-through" => pass_through = true,
            "--window-pos" => {
                let v = val()?;
                let (x, y) = v.split_once(',').ok_or("--window-pos X,Y")?;
                a.pos = Some((
                    x.parse().map_err(|_| "--window-pos")?,
                    y.parse().map_err(|_| "--window-pos")?,
                ));
            }
            "--size" => {
                let v = val()?;
                let (w, h) = v.split_once('x').ok_or("--size WxH")?;
                a.size = (
                    w.parse().map_err(|_| "--size")?,
                    h.parse().map_err(|_| "--size")?,
                );
            }
            "--audio" => {
                a.opts.audio = Some(match val()?.as_str() {
                    "null" => audio::OutputKind::Null,
                    "device" => audio::OutputKind::Device,
                    o => return Err(format!("--audio {o}: null or device")),
                })
            }
            "--mix-out" => a.opts.mix_out = Some(PathBuf::from(val()?)),
            "--master" => a.opts.master = val()?.parse().map_err(|_| "--master")?,
            "--t" => a.opts.held = Some(val()?.parse().map_err(|_| "--t")?),
            "--set" => {
                let v = val()?;
                let (k, j) = v.split_once('=').ok_or("--set key=<json>")?;
                a.opts.set.push((
                    k.to_owned(),
                    bsr_shell::json::parse(j).unwrap_or_else(|_| Json::str(j)),
                ));
            }
            "--poses" => {
                a.opts.poses = val()?
                    .split('/')
                    .map(|p| {
                        let v: Vec<f64> = p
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
            "--fov" => a.opts.fov = val()?.parse().map_err(|_| "--fov")?,
            "--settle" => a.opts.settle = val()?.parse().map_err(|_| "--settle")?,
            "--out" => a.opts.out = Some(home_path(&val()?)),
            "--script" => a.opts.script = script_entries(&val()?)?,
            "--ui-script" => a.ui_script = script_entries(&val()?)?,
            "--ui-rects" => a.ui_rects = Some(PathBuf::from(val()?)),
            "--exit-after" => a.opts.exit_after = Some(val()?.parse().map_err(|_| "--exit-after")?),
            "--clock-log" => a.opts.clock_log = Some(PathBuf::from(val()?)),
            "--song-dump" => a.opts.song_dump = Some(PathBuf::from(val()?)),
            "--bench" => a.opts.bench = Some(val()?.parse().map_err(|_| "--bench")?),
            "--bench-end" => a.opts.bench_end = Some(val()?.parse().map_err(|_| "--bench-end")?),
            "--report" => a.opts.report = Some(home_path(&val()?)),
            "--data-dir" => a.opts.data_dir = Some(PathBuf::from(val()?)),
            "--cache-dir" => a.opts.cache_dir = Some(PathBuf::from(val()?)),
            "--cache-cap-mb" => a.opts.cache_cap_mb = val()?.parse().ok(),
            "--cache-evict-dry" => a.opts.cache_dry = true,
            "--cache-evict-at" => {
                a.opts.cache_evict_at =
                    Some(val()?.parse().map_err(|_| "--cache-evict-at: seconds")?)
            }
            "--env-shot-first" => a.opts.env_shot_first = true,
            "--settings" => a.opts.settings_file = Some(PathBuf::from(val()?)),
            "--offline" => a.opts.offline.push(val()?),
            "--fail-once" => a.opts.fail_once.push(val()?),
            "--net-throttle-mbps" => {
                a.opts.net_throttle_mbps = val()?
                    .parse()
                    .map_err(|_| "--net-throttle-mbps: a number")?
            }
            "--no-range-seek" => a.opts.no_range_seek = true,
            "--hold-request" => a.opts.hold_request.push(val()?),
            "--video-bgra" => video::FORCE_BGRA.store(true, std::sync::atomic::Ordering::Relaxed),
            // The Mac's file panels answered in turn without showing them: '|' between panels, ';' between paths,
            // `cancel`: none.
            "--dialog-proof" => {
                let v = val()?;
                let answers = v
                    .split('|')
                    .map(|a| {
                        if a.trim() == "cancel" {
                            Vec::new()
                        } else {
                            a.split(';')
                                .filter(|p| !p.is_empty())
                                .map(PathBuf::from)
                                .collect()
                        }
                    })
                    .collect();
                if let Ok(mut p) = platform::DIALOG_PROOF.lock() {
                    *p = Some(answers);
                }
            }
            "--map" => map = Some(val()?),
            "--bsor" => bsor = Some(val()?),
            "--folder" => folder = Some(PathBuf::from(val()?)),
            "--maps-folder" => a.opts.maps_folder = Some(PathBuf::from(val()?)),
            "--reesabers-module" => a.opts.reesabers_module = Some(PathBuf::from(val()?)),
            "--reesabers-api" => a.opts.reesabers_api = Some(val()?),
            "--panic-at" => a.opts.panic_at = Some(val()?.parse().map_err(|_| "--panic-at")?),
            // The scheme's command: the rest of the command line is the link.
            "--url" => {
                #[cfg(windows)]
                let link = platform::raw_command_line().and_then(|c| url_after_marker(&c));
                #[cfg(not(windows))]
                let link = it.next();
                a.requests
                    .push(instance::Request::Url(link.ok_or("--url needs a link")?));
                break;
            }
            // The file types' command: every argument after it is a file (or a link: Linux's %U).
            "--open" => {
                let mut files = Vec::new();
                for v in it.by_ref() {
                    if bsr_shell::deeplink::is_link(&v) {
                        a.requests.push(instance::Request::Url(v));
                    } else if let Some(p) = instance::local_path(&v) {
                        files.push(p);
                    } else {
                        eprintln!("--open {v}: neither a file nor a link");
                    }
                }
                if !files.is_empty() {
                    a.initial_files.extend(files.iter().cloned());
                    a.requests.push(instance::Request::Files(files));
                }
                break;
            }
            "--register" | "--unregister" | "--assoc-state" => {
                a.assoc_cmd = Some(arg[2..].to_owned())
            }
            "--assoc-card" => a.opts.assoc_card = true,
            "--new-instance" => a.new_instance = true,
            "--instance-name" => a.instance_name = Some(val()?),
            s if s.starts_with("--") => extra.push((s[2..].to_owned(), val()?)),
            _ => text = Some(arg.clone()),
        }
    }
    // A bare link counts as --url, a bare playlist file as --open. Launches with a link, files or nothing at all take
    // part in the single instance.
    if let Some(t) = text.clone() {
        if bsr_shell::deeplink::is_link(&t) {
            a.requests.push(instance::Request::Url(t));
            text = None;
        } else if let Some(p) = instance::local_path(&t) {
            if p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                e.eq_ignore_ascii_case("bplist") || e.eq_ignore_ascii_case("bsorlist")
            }) {
                a.initial_files.push(p.clone());
                text = None;
            }
            a.requests.push(instance::Request::Files(vec![p]));
        }
    }
    let plain = map.is_none() && bsor.is_none() && folder.is_none() && extra.is_empty();
    a.forwardable = plain
        && (text.is_none()
            || a.requests
                .iter()
                .any(|r| matches!(r, instance::Request::Files(_))));
    // A link's whitelisted parameters become the page query; a refusal is shown once the window is up.
    for r in &a.requests {
        if let instance::Request::Url(u) = r {
            let packs = data::Data::new(None);
            match bsr_shell::deeplink::parse(u, &|p| packs.has_pack(p)) {
                Ok(link) => {
                    println!(
                        "{}",
                        serde_json::json!({"event": "deepLink", "from": "commandLine", "params": link.params.to_query(), "dropped": link.dropped})
                    );
                    params = link.params.clone();
                }
                Err(reason) => {
                    println!(
                        "{}",
                        serde_json::json!({"event": "deepLinkRefused", "from": "commandLine", "reason": reason, "link": instance::short(u)})
                    );
                    a.opts.link_refused = Some(reason);
                }
            }
            break;
        }
    }
    let mut source = match (map, bsor, folder) {
        (Some(m), Some(b), _) => Some(Source::Files { map: m, bsor: b }),
        (_, _, Some(f)) => Some(Source::preview(PreviewMap::Folder(f))),
        _ => None,
    };
    if let Some(t) = &text {
        source = load::source_of_text(t, None, &mut params)?;
    }
    // Unknown switches are page parameters (--id, --hash, --difficulty, --time, --jd, ...).
    for (k, v) in extra {
        params.set(&k, &v);
    }
    if source.is_none() {
        source = query::load_of(&params).and_then(Source::from_query);
    }
    if let Some(Source::Preview {
        mode,
        difficulty,
        pass_through: p,
        ..
    }) = &mut source
    {
        if mode.is_none() {
            *mode = params.get("mode").map(str::to_owned);
        }
        if difficulty.is_none() {
            *difficulty = params.get("difficulty").map(str::to_owned);
        }
        *p = pass_through;
    }
    if let Some(t) = params.get("t").and_then(|t| t.parse().ok()) {
        a.opts.held = Some(t);
        a.automated = true;
    }
    if let Some(ms) = params.get("time").and_then(|t| t.parse::<f64>().ok()) {
        a.opts.start_time = ms / 1000.0;
        a.opts.time_param = true;
    }
    a.opts.whole = params.get("whole") == Some("1");
    a.opts.no_mirror = params.get("mirror") == Some("0");
    a.opts.no_vivify = params.get("vivify") == Some("0");
    a.opts.no_swap = params.get("swap") == Some("0");
    a.opts.watch_poll = params.get("watch") == Some("poll");
    a.opts.diag = params.get("diag").is_some_and(|d| !d.is_empty());
    if params.get("gpuLimits") == Some("default") {
        a.default_limits = true;
    }
    a.opts.draw_bundles = params.get("bundles").map(|b| b != "0");
    a.opts.cinema_video = params
        .get("cinemaVideo")
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    a.opts.cinema_yt = params
        .get("cinemaYt")
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    a.opts.cinema_proxy = params
        .get("cinemaProxy")
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    // Percent, 0..200.
    a.opts.speed = params
        .get("speed")
        .map(bsr_shell::json::js_parse_float)
        .filter(|s| (0.0..=200.0).contains(s));
    if params.get("gameSettings") == Some("1") {
        a.opts.game_settings = true;
    }
    if let Some(fps) = params.get("bench").and_then(|b| b.parse::<f64>().ok()) {
        a.opts.bench = Some(if fps > 0.0 { fps } else { 60.0 });
        a.automated = true;
    }
    if let Some(end) = params.get("benchEnd").and_then(|b| b.parse::<f64>().ok()) {
        a.opts.bench_end = Some(end);
    }
    // A bench sweep holds the song like ?t=, from ?time=.
    if a.opts.bench.is_some() {
        a.opts.game_settings = true;
        if a.opts.held.is_none() {
            a.opts.held = Some(a.opts.start_time);
        }
    }
    // iOS simulator launches by the system carry no arguments: BSR_AUDIO / BSR_UI_SCRIPT come from launchd's environment.
    #[cfg(target_os = "ios")]
    if std::env::args().len() <= 1 {
        if std::env::var("BSR_AUDIO").as_deref() == Ok("null") {
            a.opts.audio = Some(audio::OutputKind::Null);
        }
        if let Ok(s) = std::env::var("BSR_UI_SCRIPT") {
            a.ui_script = script_entries(&s)?;
            a.automated = true;
        }
    }
    if a.no_indirect && !a.automated && !a.offscreen && !cfg!(debug_assertions) {
        return Err("--no-indirect-draws is for proof runs only (with --offscreen, --t, --poses, --ui-script ...)".into());
    }
    if a.opts.audio.is_none() {
        a.opts.audio = Some(if a.automated || a.offscreen {
            audio::OutputKind::Null
        } else {
            audio::OutputKind::Device
        });
    }
    a.dxc = gpu::dxc_path(a.dxc.as_deref(), fxc);
    a.opts.jd = bsr_shell::settings_apply::query_jd(params.get("jd"));
    a.opts.playlist = params
        .get("playlist")
        .and_then(bsr_shell::query::parse_playlist_id);
    // Only next to a replay.
    a.opts.env = params
        .get("env")
        .filter(|e| {
            !e.is_empty()
                && ["scoreId", "link", "map", "playlist"]
                    .iter()
                    .any(|k| params.get(k).is_some())
        })
        .map(str::to_owned);
    // An id, a ?hsvConfig= link or a /hsvconfig/<id> URL.
    a.opts.hsv_config = params.get("hsvConfig").and_then(|t| {
        let t = t.trim();
        if !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()) {
            return Some(t.to_owned());
        }
        let lower = t.to_ascii_lowercase();
        let after = |k: &str| {
            lower
                .find(k)
                .map(|p| {
                    t[p + k.len()..]
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect::<String>()
                })
                .filter(|d| !d.is_empty())
        };
        after("hsvconfig=").or_else(|| after("/hsvconfig/"))
    });
    a.opts.reesetup = params.get("reesetup").map(str::to_owned);
    a.opts.reesaber = params.get("reesaber").map(str::to_owned);
    a.opts.camera = CameraParams::from_query(&params);
    a.opts.view = query::view_of(&params);
    a.opts.source = source;
    a.opts.interactive = !a.automated;
    a.opts.instance_name = a.instance_name.clone();
    // The page's `document.body.clientWidth > 600`.
    a.opts.wide = a.size.0 > 600;
    Ok(a)
}

fn finish(app: &mut App, args: &Args) {
    let wav = app.audio.finish();
    let mut report = app.report();
    report["mix"] = wav.map_or(serde_json::Value::Null, |p| {
        serde_json::json!(p.display().to_string())
    });
    if let Some(p) = &args.opts.report {
        if let Err(e) = std::fs::write(p, serde_json::to_string_pretty(&report).unwrap()) {
            eprintln!("report {}: {e}", p.display());
        }
    }
    let threads: Vec<serde_json::Value> = platform::thread_cpu()
        .into_iter()
        .map(|(n, c, ms)| serde_json::json!([n, c, (ms * 10.0).round() / 10.0]))
        .collect();
    println!(
        "{}",
        serde_json::json!({"event": "threads", "threads": threads, "videoDecode": video::STATS.json(), "cinemaTickMs": (app.cinema_tick_ms() * 10.0).round() / 10.0})
    );
    println!(
        "{}",
        serde_json::json!({"event": "exit", "frames": app.frames, "firstFrameMs": app.first_frame_ms, "readyMs": app.ready_ms})
    );
}

fn limits(args: &Args) -> LimitsChoice {
    if args.default_limits {
        LimitsChoice::SpecDefault
    } else {
        LimitsChoice::Adapter
    }
}

/// macOS: logs whether wgpu's Metal device is the system's default one.
#[cfg(target_os = "macos")]
fn gpu_device_event(default_device: &Option<(String, u64)>, ours: &Option<(String, u64)>) -> bool {
    let same = matches!((default_device, ours), (Some(d), Some(o)) if d.1 == o.1);
    println!(
        "{}",
        serde_json::json!({"event": "gpuDevice", "systemDefault": default_device.as_ref().map(|d| serde_json::json!({"name": d.0, "registryID": d.1})), "wgpu": ours.as_ref().map(|d| serde_json::json!({"name": d.0, "registryID": d.1})), "same": same})
    );
    same
}

fn run_offscreen(args: Args) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let default_device = gpu::hold_system_default_device();
    let (gpu, _) = gpu::open(None, limits(&args), args.vulkan, args.dxc.as_deref())?;
    apply_no_indirect(&args);
    #[cfg(target_os = "macos")]
    gpu_device_event(&default_device, &gpu::metal_device_of(&gpu));
    let mut app = App::new(gpu, args.size.0, args.size.1, args.opts.clone())?;
    if args.dump_settings {
        println!(
            "{}",
            Json::Obj(app.settings.effective().to_vec()).stringify()
        );
        return Ok(());
    }
    let started = std::time::Instant::now();
    while !app.exit {
        app.frame(args.size.0, args.size.1);
        // No vsync offscreen: ~60 Hz so the clocks and budgets see a frame's time.
        std::thread::sleep(std::time::Duration::from_millis(16));
        if started.elapsed().as_secs() > 600 {
            eprintln!("offscreen: 10 minutes, stopping");
            break;
        }
    }
    finish(&mut app, &args);
    Ok(())
}

// ---- the window ----

struct Shell {
    args: Args,
    app: Option<App>,
    ui: Option<ui::Ui>,
    window: Option<Arc<winit::window::Window>>,
    surface: Option<wgpu::Surface<'static>>,
    config: Option<wgpu::SurfaceConfiguration>,
    error: Option<String>,
    modifiers: winit::keyboard::ModifiersState,
    scale: f64,
    cursor: (f64, f64),
    swapchain_reads: u32,
    opened: std::time::Instant,
    ui_script_at: usize,
    /// Taken after this frame's present: the swapchain image with the UI.
    ui_shot: Option<PathBuf>,
    /// Files dropped since the last frame.
    dropped: Vec<PathBuf>,
    /// The app panicked: only the crash box runs.
    crashed: bool,
    /// No frame drawn; the app's logic is paced by about_to_wait.
    minimized: bool,
    hidden_next: std::time::Instant,
    /// Occluded (winit's Occluded), or the surface gave no image NO_IMAGE_PARK frames in a row: parked as minimized,
    /// another draw tried every PARK_RETRY.
    occluded: bool,
    no_image: u32,
    retry_at: std::time::Instant,
    no_park: bool,
    /// [frames drawn, hidden ticks] since the last "loop" event.
    loop_counts: [u64; 2],
    loop_since: std::time::Instant,
    rects_written: Option<String>,
    media: Option<media::Media>,
    present_modes: Vec<wgpu::PresentMode>,
    /// Set by wgpu's device-lost callback (and Metal's removal notification on macOS).
    gpu_lost: Arc<std::sync::Mutex<Option<String>>>,
    /// The new device that draws the crash box after a loss.
    lost_gpu: Option<bsr_engine::gpu::Gpu>,
    /// --lose-device-at called Device::destroy: polled until wgpu reports the loss.
    destroyed: bool,
    /// VSync off: the frame's start, and when the next may start (twice the display's refresh).
    frame_started: std::time::Instant,
    frame_due: Option<std::time::Instant>,
    /// Files the system asked to open, batched until FILE_BATCH passes without another.
    pending_files: Vec<PathBuf>,
    pending_at: std::time::Instant,
    /// iOS ignores the event loop's exit: about_to_wait ends the process.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    quit: bool,
    redraw_events: u64,
    /// iOS: frames about_to_wait drew itself.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pumped: u64,
    /// iOS: (id, CSS px) of the fingers that began on the scene, not the UI.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    scene_touches: Vec<(u64, (f64, f64))>,
    /// iOS: between willResignActive and didBecomeActive: no frame, no GPU work, the logic asleep.
    inactive: bool,
}

/// Explorer and the desktops start one process per selected file: a .bsor and its zip arrive apart.
const FILE_BATCH: std::time::Duration = std::time::Duration::from_millis(400);

/// winit ignores the event loop's exit on iOS (UIApplicationMain never returns), so the shell remembers it too. A macro:
/// the callers hold borrows of other fields.
macro_rules! quit {
    ($shell:ident, $el:ident) => {{
        $shell.quit = true;
        $el.exit()
    }};
}

const NO_IMAGE_PARK: u32 = 3;
const PARK_RETRY: std::time::Duration = std::time::Duration::from_millis(250);

/// The last panic's message, for the crash box.
static PANIC: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn panic_message() -> String {
    with_log_hint(
        PANIC
            .lock()
            .ok()
            .and_then(|p| p.clone())
            .unwrap_or_else(|| "panic".into()),
    )
}

/// Where a tester finds the files to send.
fn with_log_hint(mut message: String) -> String {
    if let Some(dir) = platform::user_dirs().logs {
        message += &format!("\n\ncrash.log and bsr-app.log are in {}", dir.display());
    }
    message
}

/// Keeps the message for the crash box and appends it with a backtrace to crash.log beside bsr-app.log.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        let at = info
            .location()
            .map(|l| format!(" at {}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let text = format!("{msg}{at}");
        if let Ok(mut p) = PANIC.lock() {
            *p = Some(text.clone());
        }
        if let Some(dir) = platform::user_dirs().logs {
            let _ = std::fs::create_dir_all(&dir);
            let entry = format!(
                "{:?} {} {text}\n{}\n\n",
                std::time::SystemTime::now(),
                applog::version(),
                std::backtrace::Backtrace::force_capture()
            );
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("crash.log"))
            {
                use std::io::Write;
                let _ = f.write_all(entry.as_bytes());
            }
        }
        println!("{}", serde_json::json!({"event": "panic", "message": text}));
        default(info);
    }));
}

/// "Destroyed", not "Destroyed: ".
fn lost_reason(reason: wgpu::DeviceLostReason, message: &str) -> String {
    let message = message.trim();
    if message.is_empty() {
        format!("{reason:?}")
    } else {
        format!("{reason:?}: {message}")
    }
}

#[cfg(test)]
mod lost_tests {
    #[test]
    fn lost_reason_text() {
        assert_eq!(
            super::lost_reason(wgpu::DeviceLostReason::Destroyed, ""),
            "Destroyed"
        );
        assert_eq!(
            super::lost_reason(wgpu::DeviceLostReason::Destroyed, "  "),
            "Destroyed"
        );
        assert_eq!(
            super::lost_reason(
                wgpu::DeviceLostReason::Unknown,
                "Device lost: DXGI_ERROR_DEVICE_REMOVED"
            ),
            "Unknown: Device lost: DXGI_ERROR_DEVICE_REMOVED"
        );
    }
}

/// The crash box's Reload: this app again with the same arguments at the replay's time; `no_vivify`: "Play on without
/// Vivify".
fn relaunch(time_ms: Option<f64>, no_vivify: bool) {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(ms) = time_ms {
        args.push("--time".into());
        args.push(format!("{}", ms.round()));
    }
    if no_vivify {
        args.push("--vivify".into());
        args.push("0".into());
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // macOS: a new instance of the bundle through LaunchServices, so it runs as the app proper.
    #[cfg(target_os = "macos")]
    if let Some(bundle) = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        match std::process::Command::new("/usr/bin/open")
            .arg("-n")
            .arg(bundle)
            .arg("--args")
            .args(&args)
            .spawn()
        {
            Ok(c) => println!(
                "{}",
                serde_json::json!({"event": "relaunch", "open": c.id()})
            ),
            Err(e) => eprintln!("relaunch: {e}"),
        }
        return;
    }
    // AppImage: the .AppImage file again, not the binary in its mount, which goes away with this process.
    #[cfg(target_os = "linux")]
    let exe = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .unwrap_or(exe);
    match std::process::Command::new(exe).args(&args).spawn() {
        Ok(c) => println!(
            "{}",
            serde_json::json!({"event": "relaunch", "pid": c.id()})
        ),
        Err(e) => eprintln!("relaunch: {e}"),
    }
}

impl Shell {
    /// A key the UI did not take: the page's hotkeys.
    fn key(&mut self, code: winit::keyboard::KeyCode, pressed: bool) {
        use winit::keyboard::KeyCode as K;
        let shift = self.modifiers.shift_key();
        // macOS: Cmd where Windows has Ctrl.
        let ctrl = self.modifiers.control_key()
            || (cfg!(target_os = "macos") && self.modifiers.super_key());
        if pressed && code == K::KeyF && !shift && !ctrl {
            self.toggle_fullscreen();
            return;
        }
        if pressed && (code == K::Escape || (ctrl && code == K::KeyO)) {
            let has_load = self.app.as_ref().is_some_and(App::has_load);
            if let Some(ui) = &mut self.ui {
                if code == K::Escape {
                    ui.escape(has_load);
                } else {
                    ui.open_box = true;
                }
            }
            return;
        }
        if pressed && code == K::F2 {
            if let Some(ui) = &mut self.ui {
                ui.help_open = !ui.help_open;
                if ui.help_open {
                    if let Some(app) = &mut self.app {
                        app.notify("Help Guide", "keyboard");
                    }
                }
            }
            return;
        }
        if pressed && code == K::KeyH && !ctrl {
            if let (Some(ui), Some(app)) = (&mut self.ui, &mut self.app) {
                ui.manual_hidden = !ui.manual_hidden;
                app.notify(
                    if ui.manual_hidden {
                        "Controls: Hidden"
                    } else {
                        "Controls: Visible"
                    },
                    if ui.manual_hidden { "eye-slash" } else { "eye" },
                );
            }
            return;
        }
        let Some(app) = &mut self.app else { return };
        let name = format!("{code:?}");
        if !pressed {
            app.cameras.key_up(&name);
            return;
        }
        let key_code = match code {
            K::KeyF => 70,
            K::KeyQ => 81,
            K::KeyR => 82,
            K::KeyE => 69,
            _ => 0,
        };
        let (calls, notice) =
            app.cameras
                .key_down(&mut app.settings, &name, key_code, shift, false, true);
        app.dispatch(calls);
        if let Some((text, icon)) = notice {
            app.notify(text, icon);
        }
        let speed = app.base_speed();
        let alt = self.modifiers.alt_key();
        match code {
            // The map view's previous / next bookmark, by key code on any layout.
            K::BracketLeft | K::BracketRight if !ctrl && !alt => {
                app.bookmark_step(if code == K::BracketRight { 1 } else { -1 })
            }
            K::Space | K::KeyK => app.toggle_play(),
            K::KeyN if shift && !ctrl => {
                app.apply(ui::Action::PlaylistStep(1));
            }
            K::KeyP if shift && !ctrl => {
                app.apply(ui::Action::PlaylistStep(-1));
            }
            K::Comma | K::Period => app.beat_step(code == K::Period, shift),
            K::ArrowUp | K::ArrowDown => app.volume_step(code == K::ArrowUp, shift),
            K::KeyM if !ctrl => app.toggle_mute(),
            K::KeyO if !ctrl => app.toggle_loop(),
            K::KeyU if !ctrl => app.toggle_slow_mo(),
            K::KeyI if !ctrl => app.skip_intro_key(),
            K::ArrowLeft | K::ArrowRight | K::KeyJ | K::KeyL => {
                let v = app.settings.num(if shift {
                    "skipSecondsShift"
                } else {
                    "skipSeconds"
                });
                let step = (speed * if v > 0.0 { v } else { 0.0 }).max(0.01);
                let t = app.current_time();
                app.seek(if code == K::ArrowLeft || code == K::KeyJ {
                    t - step
                } else {
                    t + step
                });
            }
            K::Minus | K::Equal if !ctrl => {
                let change = if shift { 0.01 } else { 0.1 };
                let next = if code == K::Equal {
                    (speed + change).min(2.0)
                } else {
                    (speed - change).max(0.0)
                };
                app.set_speed(next);
                app.notify(
                    &format!("Speed: {}%", bsr_shell::json::js_to_fixed(next * 100.0, 0)),
                    "gauge-simple",
                );
            }
            _ => {}
        }
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(w) = &self.window {
            let on = w.fullscreen().is_none();
            w.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
        }
    }

    /// After a crash only the script's screenshots and exit run.
    fn run_crashed_script(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        let wall = self.opened.elapsed().as_secs_f64();
        while self.ui_script_at < self.args.ui_script.len()
            && self.args.ui_script[self.ui_script_at].0 <= wall
        {
            let action = self.args.ui_script[self.ui_script_at].1.clone();
            self.ui_script_at += 1;
            let (name, arg) = action.split_once(':').unwrap_or((action.as_str(), ""));
            match name {
                "uishot" => self.ui_shot = Some(home_path(arg)),
                "exit" => quit!(self, el),
                _ => {}
            }
        }
    }

    /// The --ui-script's actions due now.
    fn run_ui_script(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        let wall = self.opened.elapsed().as_secs_f64();
        while self.ui_script_at < self.args.ui_script.len()
            && self.args.ui_script[self.ui_script_at].0 <= wall
        {
            let action = self.args.ui_script[self.ui_script_at].1.clone();
            self.ui_script_at += 1;
            if let Some(k) = action.strip_prefix("key:") {
                use winit::keyboard::KeyCode as K;
                let code = match k {
                    "O" => Some(K::KeyO),
                    "M" => Some(K::KeyM),
                    "H" => Some(K::KeyH),
                    "K" => Some(K::KeyK),
                    "J" => Some(K::KeyJ),
                    "L" => Some(K::KeyL),
                    "Up" => Some(K::ArrowUp),
                    "Down" => Some(K::ArrowDown),
                    "Comma" => Some(K::Comma),
                    "Period" => Some(K::Period),
                    "F2" => Some(K::F2),
                    "Esc" => Some(K::Escape),
                    "]" => Some(K::BracketRight),
                    "[" => Some(K::BracketLeft),
                    "U" => Some(K::KeyU),
                    "I" => Some(K::KeyI),
                    "Minus" => Some(K::Minus),
                    "Equal" => Some(K::Equal),
                    _ => None,
                };
                println!(
                    "{}",
                    serde_json::json!({"event": "uiScript", "at": wall, "action": action})
                );
                if let Some(c) = code {
                    self.key(c, true);
                    self.key(c, false);
                }
                continue;
            }
            #[cfg(target_os = "ios")]
            if self.ios_script(el, wall, &action) {
                continue;
            }
            let (Some(app), Some(ui)) = (&mut self.app, &mut self.ui) else {
                return;
            };
            let (name, arg) = action.split_once(':').unwrap_or((action.as_str(), ""));
            println!(
                "{}",
                serde_json::json!({"event": "uiScript", "at": wall, "action": action})
            );
            match name {
                "ctx" => {
                    let v: Vec<f32> = arg
                        .split(',')
                        .filter_map(|x| x.trim().parse().ok())
                        .collect();
                    if v.len() == 2 {
                        ui.ctx_menu = Some(egui::pos2(v[0], v[1]));
                    }
                }
                // copy:<time 0/1>,<camera 0/1>
                "copy" => {
                    let v: Vec<&str> = arg.split(',').collect();
                    app.copy_link(v.first() == Some(&"1"), v.get(1) == Some(&"1"));
                    ui.ctx_menu = None;
                }
                "copyapp" => {
                    app.copy_app_link();
                    ui.ctx_menu = None;
                }
                "link" => {
                    if app.open_link(arg, "uiScript") && app.has_load() {
                        ui.open_box = false;
                    }
                }
                "drop" => ui.drop_hover = arg == "1",
                "random" => app.random_action(match arg {
                    "cancel" => "cancel",
                    "reroll" => "reroll",
                    _ => "play",
                }),
                "open" => ui.open_box = true,
                "close" => ui.open_box = false,
                "tab" => ui.open_maps = arg == "maps",
                "text" => ui.open_text = arg.to_owned(),
                "submit" => {
                    let a = ui::Action::Open {
                        text: ui.open_text.trim().to_owned(),
                        maps: ui.open_maps,
                    };
                    ui.open_box = false;
                    app.apply(a);
                }
                "settings" => {
                    ui.settings_open = !arg.is_empty();
                    ui.tab = ui::Tab::of(arg);
                }
                "popover" => {
                    ui.popover = match arg {
                        "speed" => Some(ui::Popover::Speed),
                        "volume" => Some(ui::Popover::Volume),
                        _ => None,
                    }
                }
                "picker" => ui.picker_open = arg != "0",
                "move" => {
                    let v: Vec<f32> = arg
                        .split(',')
                        .filter_map(|x| x.trim().parse().ok())
                        .collect();
                    if v.len() == 2 {
                        if let Some(w) = &self.window {
                            let _ = w.set_cursor_position(winit::dpi::LogicalPosition::new(
                                v[0] as f64,
                                v[1] as f64,
                            ));
                        }
                    }
                }
                "play" | "pause" => app.toggle_play(),
                "seek" => app.seek(arg.parse().unwrap_or(0.0)),
                "pass" => {
                    app.apply(ui::Action::PassThrough(arg == "1"));
                }
                // notes:cut|pass|zen; section:<tab>,<heading>
                "notes" => app.set_notes(arg),
                "section" => {
                    if let Some((tab, heading)) = arg.split_once(',') {
                        ui.show_section(
                            ui::Tab::of(tab),
                            Box::leak(heading.to_owned().into_boxed_str()),
                        );
                    }
                }
                "pov" => {
                    app.apply(ui::Action::Pov(arg == "1"));
                }
                "set" => {
                    if let Some((k, v)) = arg.split_once('=') {
                        let v = bsr_shell::json::parse(v).unwrap_or_else(|_| Json::str(v));
                        app.set(k, v);
                    }
                }
                "uishot" => self.ui_shot = Some(home_path(arg)),
                // ree:inner:settings|reesabers | ree:browse | ree:setup | ree:group:<list>:<index> (the Sabers tab's ReeSabers inner tab)
                "ree" => ui.ree.script(arg),
                // The map view: lb:0|1, score:<id>, back, step:<box>,<dir>, bm:<dir>, precision:n,d,n,d, prefetch:<id>
                "lb" => ui.lb_open = arg != "0",
                "score" => {
                    app.apply(ui::Action::OpenScore(arg.to_owned()));
                }
                "back" => {
                    app.apply(ui::Action::BackToPreview);
                }
                "step" => {
                    let v: Vec<i32> = arg
                        .split(',')
                        .filter_map(|x| x.trim().parse().ok())
                        .collect();
                    if v.len() == 2 {
                        app.map_view_step(v[0].max(0) as usize, v[1]);
                    }
                }
                "bm" => app.bookmark_step(arg.parse().unwrap_or(1)),
                "precision" => {
                    let v: Vec<u32> = arg
                        .split(',')
                        .filter_map(|x| x.trim().parse().ok())
                        .collect();
                    if v.len() == 4 {
                        app.set_precision([[v[0], v[1]], [v[2], v[3]]]);
                    }
                }
                "prefetch" => app.prefetch(arg.to_owned()),
                "glassbench" => ui::glass::BENCH.store(true, std::sync::atomic::Ordering::Relaxed),
                // A file dialog's button (answered by --dialog-proof on the Mac).
                "dialog" => {
                    use crate::platform::FileDialog as F;
                    let kind = match arg {
                        "StartReplays" => Some(F::StartReplays),
                        "StartMaps" => Some(F::StartMaps),
                        "OpenReplays" => Some(F::OpenReplays),
                        "ImportSettings" => Some(F::ImportSettings),
                        "ExportSettings" => Some(F::ExportSettings),
                        "ImportHsv" => Some(F::ImportHsv),
                        "OpenPlaylist" => Some(F::OpenPlaylist),
                        "HitSound" => Some(F::HitSound),
                        _ => None,
                    };
                    match kind {
                        Some(k) => {
                            app.apply(ui::Action::FileDialog(k));
                        }
                        None if arg == "Folder" => {
                            app.apply(ui::Action::PickMapsFolder);
                        }
                        None if arg == "ExportHsv" => {
                            app.apply(ui::Action::HsvExport);
                        }
                        None => eprintln!("ui-script: unknown dialog {arg}"),
                    }
                }
                "seekslow" => app.seek_before_slow(),
                "lbpick" => app.lb_pick(arg.parse().unwrap_or(0)),
                // mapsrc:1 = My maps
                "mapsrc" => {
                    app.apply(ui::Action::MapsLocal(arg == "1"));
                }
                "wip" => {
                    app.apply(ui::Action::MapsWip(arg == "1"));
                }
                "filter" => ui.maps_filter = arg.to_owned(),
                "mymap" => {
                    if app.open_my_map(arg.parse().unwrap_or(0)) {
                        ui.open_box = false;
                    }
                }
                // X11: key presses the app sends to its own window, delivered by winit as real ones (xkey:ctrl+v, ...).
                #[cfg(target_os = "linux")]
                "xkey" => {
                    if let Some(w) = &self.window {
                        let r = platform::linux::x11_proof_input(w, arg);
                        println!(
                            "{}",
                            serde_json::json!({"event": "xkey", "spec": arg, "ok": r.is_ok(), "error": r.err()})
                        );
                    }
                }
                "window" => {
                    if let Some(w) = &self.window {
                        match arg {
                            "min" => w.set_minimized(true),
                            "restore" => w.set_minimized(false),
                            "hide" => w.set_visible(false),
                            "show" => w.set_visible(true),
                            _ => eprintln!("ui-script: window:{arg}?"),
                        }
                    }
                }
                "exit" => quit!(self, el),
                _ => eprintln!("ui-script: unknown action {action}"),
            }
        }
    }

    /// The app's frames stop and a new device on a new surface draws the crash box (else the window stays black).
    fn device_lost(&mut self, reason: String) {
        println!(
            "{}",
            serde_json::json!({"event": "deviceLost", "reason": reason})
        );
        self.crashed = true;
        if let Some(app) = &mut self.app {
            app.audio.pause();
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        // The old surface goes first: a window takes one swapchain at a time.
        self.surface = None;
        let opened = gpu::open(
            Some(window.clone()),
            LimitsChoice::Adapter,
            self.args.vulkan,
            None,
        )
        .and_then(|(g, s)| {
            let s = s.ok_or("no surface")?;
            let size = surface_size(&window);
            let mut config = gpu::surface_config(&g, &s, size.width, size.height)?;
            if s.get_capabilities(&g.adapter)
                .usages
                .contains(wgpu::TextureUsages::COPY_SRC)
            {
                config.usage |= wgpu::TextureUsages::COPY_SRC;
            }
            s.configure(&g.device, &config);
            let max_side = g.device.limits().max_texture_dimension_2d as usize;
            let ui = ui::Ui::new(&window, &g.device, gpu::SCENE_FORMAT, max_side)?;
            Ok((g, s, config, ui))
        });
        match opened {
            Ok((g, s, config, mut ui)) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "deviceReplaced", "adapter": format!("{:?}", g.adapter.get_info().name)})
                );
                ui.crash = Some(with_log_hint(format!(
                    "The graphics device was lost ({reason}). Reload starts the app again."
                )));
                // egui-winit takes a button press only after a pointer move: a click on Reload without a move did nothing.
                let position = winit::dpi::PhysicalPosition::new(
                    self.cursor.0 * self.scale,
                    self.cursor.1 * self.scale,
                );
                let moved = winit::event::WindowEvent::CursorMoved {
                    device_id: winit::event::DeviceId::dummy(),
                    position,
                };
                ui.on_event(&window, &moved);
                self.ui = Some(ui);
                self.surface = Some(s);
                self.config = Some(config);
                self.lost_gpu = Some(g);
            }
            Err(e) => eprintln!("after the lost device, no other: {e}"),
        }
    }

    /// After a lost device: the crash box alone on the new device.
    fn redraw_lost(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        if self.minimized || self.parked(false) {
            return;
        }
        self.loop_counts[0] += 1;
        self.run_crashed_script(el);
        let (Some(g), Some(s), Some(c), Some(window), Some(ui), Some(app)) = (
            &self.lost_gpu,
            &self.surface,
            &self.config,
            &self.window,
            &mut self.ui,
            &self.app,
        ) else {
            return;
        };
        let reload = ui
            .run(window, &ui::View::default(), &app.settings)
            .into_iter()
            .any(|a| matches!(a, ui::Action::Reload));
        if self.args.ui_rects.is_some() {
            let (press, release, pos) = ui.ctx.input(|i| {
                (
                    i.pointer.any_pressed(),
                    i.pointer.any_released(),
                    i.pointer.interact_pos(),
                )
            });
            if press || release {
                println!(
                    "{}",
                    serde_json::json!({"event": "lostInput", "press": press, "release": release, "at": pos.map(|p| [p.x, p.y]), "reload": reload})
                );
            }
        }
        if reload {
            let t = app.current_time_after_crash();
            relaunch(t.map(|t| t * 1000.0), false);
            quit!(self, el);
            return;
        }
        if let wgpu::CurrentSurfaceTexture::Success(f)
        | wgpu::CurrentSurfaceTexture::Suboptimal(f) = s.get_current_texture()
        {
            let view = f
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let mut enc = g
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("lost: ui"),
                });
            {
                let _clear = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("lost: clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            ui.paint(
                &g.device,
                &g.queue,
                &mut enc,
                &view,
                [c.width, c.height],
                None,
            );
            g.queue.submit(Some(enc.finish()));
            if let Some(path) = self.ui_shot.take() {
                if c.usage.contains(wgpu::TextureUsages::COPY_SRC) {
                    save_opaque(g, &f.texture, &path);
                    println!(
                        "{}",
                        serde_json::json!({"event": "uiShot", "path": path.display().to_string()})
                    );
                }
            }
            g.queue.present(f);
        }
        #[cfg(not(target_os = "ios"))]
        window.request_redraw();
        self.write_rects();
    }

    fn redraw(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        if self.lost_gpu.is_none() {
            if let (Some(at), Some(app)) = (self.args.lose_device_at, &self.app) {
                if self.opened.elapsed().as_secs_f64() >= at {
                    self.args.lose_device_at = None;
                    self.destroyed = true;
                    println!(
                        "{}",
                        serde_json::json!({"event": "deviceDestroy", "at": at})
                    );
                    app.player.gpu().device.destroy();
                }
            }
            // wgpu reports a destroyed device lost at a poll once its queue has drained.
            if let (true, Some(app)) = (self.destroyed, &self.app) {
                let _ = app.player.gpu().device.poll(wgpu::PollType::Poll);
            }
            let reason = self.gpu_lost.lock().ok().and_then(|mut l| l.take());
            if let Some(reason) = reason {
                self.device_lost(reason);
            }
        }
        if self.lost_gpu.is_some() {
            self.redraw_lost(el);
            return;
        }
        // The VSync setting applies as it changes.
        if let (Some(app), Some(s), Some(c)) = (&self.app, &self.surface, &mut self.config) {
            let want = self
                .args
                .present_mode
                .filter(|m| self.present_modes.contains(m))
                .unwrap_or_else(|| gpu::present_mode(&self.present_modes, app.vsync()));
            if c.present_mode != want {
                c.present_mode = want;
                s.configure(&app.player.gpu().device, c);
                println!(
                    "{}",
                    serde_json::json!({"event": "presentMode", "mode": format!("{want:?}"), "vsync": app.vsync()})
                );
            }
        }
        // about_to_wait ticks the app's logic instead.
        if self.minimized || self.parked(false) {
            return;
        }
        self.frame_started = std::time::Instant::now();
        self.frame_due = None;
        self.loop_counts[0] += 1;
        if !self.crashed {
            self.run_ui_script(el);
        }
        let fullscreen = self
            .window
            .as_ref()
            .is_some_and(|w| w.fullscreen().is_some());
        self.open_dropped();
        let (Some(app), Some(_), Some(c), Some(window)) =
            (&mut self.app, &self.surface, &self.config, &self.window)
        else {
            return;
        };
        // A panic in the frame or the UI pass shows the crash box over the last frame.
        let mut fullscreen_toggle = false;
        let mut reload = false;
        let mut no_vivify = false;
        if !self.crashed {
            let ui = &mut self.ui;
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // pixelRatio: rendered pixels per screen pixel (0 / NaN: 1).
                let ratio = app.settings.num("pixelRatio");
                let ratio = if ratio.is_finite() && ratio > 0.0 {
                    ratio.clamp(0.1, 3.0)
                } else {
                    1.0
                };
                let max = app.player.gpu().device.limits().max_texture_dimension_2d;
                let scaled = |v: u32| ((v as f64 * ratio).round() as u32).clamp(1, max);
                app.frame(scaled(c.width), scaled(c.height));
                // The UI's actions show in the next frame's scene.
                if let Some(ui) = ui {
                    let view = app.view(fullscreen);
                    for a in ui.run(window, &view, &app.settings) {
                        if !app.apply(a) {
                            fullscreen_toggle = true;
                        }
                    }
                    let size = ui.ctx.content_rect().size();
                    app.env_shots.metrics = Some((size.x, size.y, ui.ctx.pixels_per_point()));
                }
            }));
            if r.is_err() {
                self.crashed = true;
                app.audio.pause();
                if let Some(ui) = &mut self.ui {
                    ui.crash = Some(panic_message());
                }
                // --ui-rects runs keep the crash box for real clicks.
                if self.args.automated
                    && self.args.ui_script.is_empty()
                    && self.args.ui_rects.is_none()
                {
                    quit!(self, el);
                    return;
                }
            }
        } else if let Some(ui) = &mut self.ui {
            for a in ui.run(window, &crate::ui::View::default(), &app.settings) {
                if matches!(a, crate::ui::Action::Reload) {
                    reload = true;
                }
                if matches!(a, crate::ui::Action::ReloadNoVivify) {
                    reload = true;
                    no_vivify = true;
                }
            }
        }
        if reload {
            let t = app.current_time_after_crash();
            relaunch(t.map(|t| t * 1000.0), no_vivify);
            quit!(self, el);
            return;
        }
        if !self.crashed {
            if let (Some(m), Some(app)) = (&mut self.media, &mut self.app) {
                for c in m.commands() {
                    app.media_command(c);
                }
                let state = app.media_state();
                if let Some(news) = m.update(state.as_ref()) {
                    println!("{}", serde_json::json!({"event": "media", "sent": news}));
                }
            }
            if let (Some(m), Some(&at)) = (&self.media, self.args.media_readback.first()) {
                let wall = self.opened.elapsed().as_secs_f64();
                if wall >= at {
                    self.args.media_readback.remove(0);
                    println!(
                        "{}",
                        serde_json::json!({"event": "mediaReadback", "at": (wall * 100.0).round() / 100.0, "available": m.available, "info": m.readback()})
                    );
                }
            }
        }
        if self.crashed {
            self.run_crashed_script(el);
        }
        self.write_rects();
        let (Some(app), Some(s), Some(c), Some(_)) =
            (&mut self.app, &self.surface, &self.config, &self.window)
        else {
            return;
        };
        let mut presented = false;
        match s.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                presented = true;
                let gpu = app.player.gpu();
                app.scene.copy_to(gpu, &f.texture);
                if let Some(ui) = &mut self.ui {
                    let view = f
                        .texture
                        .create_view(&wgpu::TextureViewDescriptor::default());
                    let mut enc =
                        gpu.device
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("ui"),
                            });
                    ui.paint(
                        &gpu.device,
                        &gpu.queue,
                        &mut enc,
                        &view,
                        [c.width, c.height],
                        Some(&app.scene.texture),
                    );
                    gpu.queue.submit(Some(enc.finish()));
                }
                let readable = c.usage.contains(wgpu::TextureUsages::COPY_SRC);
                // --read-swapchain: each shot's swapchain image too.
                if readable && app.shots.len() as u32 > self.swapchain_reads {
                    self.swapchain_reads = app.shots.len() as u32;
                    let path = app.shots.last().unwrap().with_extension("swap.png");
                    save_opaque(gpu, &f.texture, &path);
                }
                if let Some(path) = self.ui_shot.take() {
                    if readable {
                        save_opaque(gpu, &f.texture, &path);
                        println!(
                            "{}",
                            serde_json::json!({"event": "uiShot", "path": path.display().to_string()})
                        );
                    } else {
                        eprintln!("uishot: the swapchain takes no copies");
                    }
                }
                gpu.queue.present(f);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                s.configure(&app.player.gpu().device, c)
            }
            // macOS: a hidden or covered window's layer gives no drawable, at once.
            _ => {
                self.no_image += 1;
                if self.no_image == NO_IMAGE_PARK {
                    println!(
                        "{}",
                        serde_json::json!({"event": "surfaceParked", "parked": !self.no_park})
                    );
                }
                self.retry_at = std::time::Instant::now() + PARK_RETRY;
            }
        }
        if presented {
            if self.no_image >= NO_IMAGE_PARK {
                println!(
                    "{}",
                    serde_json::json!({"event": "surfaceParked", "parked": false, "after": self.no_image})
                );
            }
            self.no_image = 0;
        }
        let exit = app.exit;
        // Mailbox is bounded by the swapchain itself (D3D12's at twice the refresh).
        let unsynced = c.present_mode == wgpu::PresentMode::Immediate;
        if fullscreen_toggle {
            self.toggle_fullscreen();
        }
        if exit {
            quit!(self, el);
        } else if let Some(w) = &self.window {
            // Immediate is capped at twice the display's refresh, as Mailbox is: uncapped it burns CPU and GPU on frames
            // the display never shows.
            if unsynced {
                let hz = w
                    .current_monitor()
                    .and_then(|m| m.refresh_rate_millihertz())
                    .map_or(60.0, |mhz| f64::from(mhz) / 1000.0)
                    .clamp(30.0, 500.0);
                self.frame_due =
                    Some(self.frame_started + std::time::Duration::from_secs_f64(1.0 / (2.0 * hz)));
            } else {
                // iOS: about_to_wait draws the next frame itself.
                #[cfg(not(target_os = "ios"))]
                w.request_redraw();
            }
        }
    }
}

impl Shell {
    /// --ui-rects: the client origin (physical px), egui's pixels per point and each named control's rect (points) and
    /// state, written atomically when they change.
    fn write_rects(&mut self) {
        let (Some(path), Some(ui), Some(w)) = (&self.args.ui_rects, &mut self.ui, &self.window)
        else {
            return;
        };
        let Some(p) = ui.probe.take() else { return };
        let origin = w.inner_position().map(|p| [p.x, p.y]).unwrap_or([0, 0]);
        let size = w.inner_size();
        let rects: serde_json::Map<String, serde_json::Value> =
            p.0.iter()
                .map(|(n, r, s)| (n.clone(), serde_json::json!({"r": r, "on": s})))
                .collect();
        let text = serde_json::json!({"origin": origin, "size": [size.width, size.height], "ppp": ui.ctx.pixels_per_point(), "rects": rects}).to_string();
        if self.rects_written.as_deref() == Some(text.as_str()) {
            return;
        }
        let tmp = path.with_extension("part");
        if std::fs::write(&tmp, &text).is_ok() && std::fs::rename(&tmp, path).is_ok() {
            self.rects_written = Some(text);
        }
    }

    /// A parked window runs the app's logic every 10 ms without drawing (the page's timers in a hidden tab); Windows
    /// otherwise spins the loop on presents that return at once.
    fn hidden_tick(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        let now = std::time::Instant::now();
        // A lost device answers nothing until redraw has put the crash box up.
        if self.crashed || now < self.hidden_next || self.gpu_lost.lock().is_ok_and(|l| l.is_some())
        {
            return;
        }
        self.hidden_next = now + std::time::Duration::from_millis(10);
        self.run_ui_script(el);
        self.open_dropped();
        let (Some(app), Some(c)) = (&mut self.app, &self.config) else {
            return;
        };
        self.loop_counts[1] += 1;
        app.hidden = true;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            app.frame(c.width, c.height)
        }));
        app.hidden = false;
        if r.is_err() {
            self.crashed = true;
            app.audio.pause();
            if let Some(ui) = &mut self.ui {
                ui.crash = Some(panic_message());
            }
        } else if let Some(m) = &mut self.media {
            for c in m.commands() {
                app.media_command(c);
            }
            let state = app.media_state();
            let _ = m.update(state.as_ref());
        }
        if app.exit {
            quit!(self, el);
        }
    }

    /// Parked: nothing drawn, the logic paced as minimized. `waiting`: asked for the loop's wait; else for a draw, which
    /// a due retry allows.
    fn parked(&self, waiting: bool) -> bool {
        self.inactive
            || (!self.no_park
                && (self.occluded
                    || (self.no_image >= NO_IMAGE_PARK
                        && (waiting || std::time::Instant::now() < self.retry_at))))
    }

    /// Dropped files and the system's open-documents files, opened together.
    fn open_dropped(&mut self) {
        let (Some(app), false) = (&mut self.app, self.dropped.is_empty() || self.crashed) else {
            return;
        };
        let files = std::mem::take(&mut self.dropped);
        if app.open_files(&files) {
            if let Some(ui) = &mut self.ui {
                ui.open_box = false;
            }
        }
    }

    /// Links and files from other launches and the system. Only forwarded requests bring the window to the front: on
    /// macOS LaunchServices activates the app itself (and `open -g` asks it not to).
    fn take_requests(&mut self) {
        if self.app.is_none() || self.crashed {
            return;
        }
        let mut front = false;
        for inc in instance::take_incoming() {
            let kind = match &inc.request {
                instance::Request::Url(_) => "url",
                instance::Request::Files(_) => "files",
                instance::Request::Activate => "activate",
            };
            println!(
                "{}",
                serde_json::json!({"event": "forwarded", "via": inc.via, "fromPid": inc.from_pid, "kind": kind, "pid": std::process::id()})
            );
            front = true;
            match inc.request {
                instance::Request::Url(u) => {
                    // A link that loads closes the open box, as a drop does.
                    if self
                        .app
                        .as_mut()
                        .is_some_and(|app| app.open_link(&u, inc.via) && app.has_load())
                    {
                        if let Some(ui) = &mut self.ui {
                            ui.open_box = false;
                        }
                    }
                }
                instance::Request::Files(f) => {
                    self.pending_files.extend(f);
                    self.pending_at = std::time::Instant::now();
                }
                instance::Request::Activate => {}
            }
        }
        let via = if cfg!(target_os = "ios") {
            "scene"
        } else {
            "appleEvent"
        };
        for u in platform::take_opened_urls() {
            if self
                .app
                .as_mut()
                .is_some_and(|app| app.open_link(&u, via) && app.has_load())
            {
                if let Some(ui) = &mut self.ui {
                    ui.open_box = false;
                }
            }
        }
        if !self.pending_files.is_empty() && self.pending_at.elapsed() >= FILE_BATCH {
            let files = std::mem::take(&mut self.pending_files);
            println!(
                "{}",
                serde_json::json!({"event": "fileBatch", "files": files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
            );
            self.dropped.extend(files);
        }
        if front {
            self.to_front();
        }
    }

    /// Wayland lets no client take the focus: the window asks for attention there.
    fn to_front(&self) {
        let Some(w) = &self.window else { return };
        let minimized = w.is_minimized();
        if minimized == Some(true) {
            w.set_minimized(false);
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        w.focus_window();
        #[cfg(target_os = "linux")]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if matches!(
                w.window_handle().map(|h| h.as_raw()),
                Ok(RawWindowHandle::Wayland(_))
            ) {
                w.request_user_attention(Some(winit::window::UserAttentionType::Informational));
            }
        }
        println!(
            "{}",
            serde_json::json!({"event": "toFront", "minimizedBefore": minimized})
        );
    }

    /// Automated runs: frames drawn and hidden ticks per 2 s.
    fn loop_event(&mut self) {
        if !self.args.automated || self.loop_since.elapsed().as_secs_f64() < 2.0 {
            return;
        }
        let secs = self.loop_since.elapsed().as_secs_f64();
        #[allow(unused_mut)]
        let mut e = serde_json::json!({"event": "loop", "secs": (secs * 1000.0).round() / 1000.0, "frames": self.loop_counts[0], "hiddenTicks": self.loop_counts[1], "minimized": self.minimized, "cpu": platform::process_cpu_seconds()});
        // phys_footprint is what jetsam counts.
        #[cfg(target_os = "ios")]
        {
            e["redrawEvents"] = self.redraw_events.into();
            e["pumped"] = self.pumped.into();
            e["footprintMB"] = platform::ios::phys_footprint_mb().into();
            e["availableMB"] = platform::ios::available_memory_mb().into();
            e["inactive"] = self.inactive.into();
            self.pumped = 0;
        }
        self.redraw_events = 0;
        println!("{e}");
        self.loop_counts = [0, 0];
        self.loop_since = std::time::Instant::now();
    }
}

/// iOS / iPadOS: touches, activation, memory warnings, synthetic test input.
#[cfg(target_os = "ios")]
impl Shell {
    /// egui has had the touch already; one that began where no UI is belongs to the scene's camera or the end screen's
    /// RESTART SONG panel.
    fn touch(&mut self, t: &winit::event::Touch) {
        use winit::event::TouchPhase as P;
        let p = (t.location.x / self.scale, t.location.y / self.scale);
        let view = self.config.as_ref().map_or((0.0, 0.0), |c| {
            (
                f64::from(c.width) / self.scale,
                f64::from(c.height) / self.scale,
            )
        });
        let over_ui = self
            .ui
            .as_ref()
            .is_some_and(|u| u.over_ui(p.0 as f32, p.1 as f32));
        let Some(app) = &mut self.app else { return };
        let mine = self.scene_touches.iter().any(|x| x.0 == t.id);
        if self.args.automated && t.phase == P::Started {
            println!(
                "{}",
                serde_json::json!({"event": "touch", "phase": "Started", "id": t.id, "at": [p.0, p.1], "overUi": over_ui, "hasLoad": app.has_load()})
            );
        }
        match t.phase {
            P::Started => {
                if over_ui || !app.has_load() {
                    return;
                }
                if self.scene_touches.is_empty() && app.restart_button_at(p.0, p.1, view.0, view.1)
                {
                    app.restart();
                    return;
                }
                self.scene_touches.push((t.id, p));
                let list: Vec<(f64, f64)> = self.scene_touches.iter().map(|x| x.1).collect();
                app.cameras.touch_start(&list);
            }
            P::Moved if mine => {
                if let Some(x) = self.scene_touches.iter_mut().find(|x| x.0 == t.id) {
                    x.1 = p;
                }
                let list: Vec<(f64, f64)> = self.scene_touches.iter().map(|x| x.1).collect();
                app.cameras.touch_move(&list, view);
            }
            P::Ended | P::Cancelled if mine => {
                self.scene_touches.retain(|x| x.0 != t.id);
                app.cameras.touch_end();
            }
            _ => {}
        }
        if self.args.automated && matches!(t.phase, P::Ended | P::Cancelled) {
            let camera = self.app.as_ref().map(|a| a.cameras.position_query());
            println!(
                "{}",
                serde_json::json!({"event": "touch", "phase": format!("{:?}", t.phase), "id": t.id, "at": [p.0, p.1], "overUi": over_ui, "scene": self.scene_touches.len(), "camera": camera})
            );
        }
    }

    /// Leaving: the replay pauses and the settings are saved (iOS stops the app soon after), and nothing more goes to the
    /// GPU (iOS ends an app that uses it in the background). Back: the surface is configured again (its drawables may be
    /// gone); the replay stays paused.
    fn set_inactive(&mut self, on: bool) {
        if on == self.inactive {
            return;
        }
        self.inactive = on;
        let mut paused = false;
        if on {
            if let Some(app) = &mut self.app {
                if app.audio.clock.playing {
                    app.toggle_play();
                    paused = true;
                }
                app.save_settings_now();
            }
            self.scene_touches.clear();
        } else if let (Some(app), Some(s), Some(c)) = (&self.app, &self.surface, &self.config) {
            s.configure(&app.player.gpu().device, c);
            self.no_image = 0;
        }
        println!(
            "{}",
            serde_json::json!({"event": "lifecycle", "inactive": on, "paused": paused, "footprintMB": platform::ios::phys_footprint_mb()})
        );
    }

    /// A pause the audio session asked for (an interruption, headphones out).
    fn audio_pause(&mut self) {
        let Some(why) = platform::ios::take_pause_request() else {
            return;
        };
        let Some(app) = &mut self.app else { return };
        if app.audio.clock.playing {
            app.toggle_play();
            app.notify(
                if why == "headphones" {
                    "Paused: headphones disconnected"
                } else {
                    "Paused"
                },
                "pause",
            );
        }
        println!("{}", serde_json::json!({"event": "audioPause", "why": why}));
    }

    /// A touch at the window-event level, the same path as a finger's; `x`, `y` in points.
    fn inject_touch(
        &mut self,
        el: &winit::event_loop::ActiveEventLoop,
        phase: winit::event::TouchPhase,
        id: u64,
        x: f64,
        y: f64,
    ) {
        let Some(w) = self.window.clone() else { return };
        let location = winit::dpi::PhysicalPosition::new(x * self.scale, y * self.scale);
        let t = winit::event::Touch {
            device_id: winit::event::DeviceId::dummy(),
            phase,
            location,
            force: None,
            id,
        };
        <Self as winit::application::ApplicationHandler>::window_event(
            self,
            el,
            w.id(),
            winit::event::WindowEvent::Touch(t),
        );
    }

    /// touch:<start|move|end>,<id>,<x>,<y>; tap:<x>,<y>; drag:<x1>,<y1>,<x2>,<y2>,<secs>; pinch:<cx>,<cy>,<from>,<to>,<secs>;
    /// type:<text> (\b: backspace); orient:<portrait|landscape|any>; picker:dismiss; memwarn; openurl:<link>.
    fn ios_script(
        &mut self,
        el: &winit::event_loop::ActiveEventLoop,
        wall: f64,
        action: &str,
    ) -> bool {
        use winit::event::TouchPhase as P;
        let (name, arg) = action.split_once(':').unwrap_or((action, ""));
        let nums: Vec<f64> = arg
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect();
        let mut later = Vec::new();
        match name {
            "touch" => {
                let v: Vec<&str> = arg.split(',').collect();
                let phase = match v.first().copied() {
                    Some("start") => P::Started,
                    Some("move") => P::Moved,
                    Some("cancel") => P::Cancelled,
                    _ => P::Ended,
                };
                let n: Vec<f64> = v
                    .iter()
                    .skip(1)
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                if n.len() == 3 {
                    self.inject_touch(el, phase, n[0] as u64, n[1], n[2]);
                }
            }
            "tap" if nums.len() == 2 => {
                self.inject_touch(el, P::Started, 1, nums[0], nums[1]);
                later.push((wall + 0.1, format!("touch:end,1,{},{}", nums[0], nums[1])));
            }
            "drag" if nums.len() == 5 => {
                let (steps, secs) = ((nums[4] * 30.0).ceil().max(1.0) as usize, nums[4]);
                self.inject_touch(el, P::Started, 2, nums[0], nums[1]);
                for k in 1..=steps {
                    let f = k as f64 / steps as f64;
                    let (x, y) = (
                        nums[0] + (nums[2] - nums[0]) * f,
                        nums[1] + (nums[3] - nums[1]) * f,
                    );
                    later.push((wall + secs * f, format!("touch:move,2,{x},{y}")));
                }
                later.push((
                    wall + secs + 0.05,
                    format!("touch:end,2,{},{}", nums[2], nums[3]),
                ));
            }
            "pinch" if nums.len() == 5 => {
                let (cx, cy, from, to, secs) = (nums[0], nums[1], nums[2], nums[3], nums[4]);
                let steps = (secs * 30.0).ceil().max(1.0) as usize;
                self.inject_touch(el, P::Started, 3, cx - from / 2.0, cy);
                self.inject_touch(el, P::Started, 4, cx + from / 2.0, cy);
                for k in 1..=steps {
                    let d = from + (to - from) * k as f64 / steps as f64;
                    let at = wall + secs * k as f64 / steps as f64;
                    later.push((at, format!("touch:move,3,{},{cy}", cx - d / 2.0)));
                    later.push((at, format!("touch:move,4,{},{cy}", cx + d / 2.0)));
                }
                later.push((
                    wall + secs + 0.05,
                    format!("touch:end,3,{},{cy}", cx - to / 2.0),
                ));
                later.push((
                    wall + secs + 0.05,
                    format!("touch:end,4,{},{cy}", cx + to / 2.0),
                ));
            }
            "type" => {
                if let Some(w) = &self.window {
                    platform::ios::type_text(w, &arg.replace("\\b", "\u{8}"));
                }
            }
            "orient" => platform::ios::request_orientation(arg),
            "picker" if arg == "dismiss" => platform::ios::dismiss_picker(),
            "memwarn" => platform::ios::post_memory_warning(),
            "openurl" => platform::ios::open_own_link(arg),
            _ => return false,
        }
        println!(
            "{}",
            serde_json::json!({"event": "uiScript", "at": wall, "action": action})
        );
        // Follow-ups go into the script in time order.
        for (at, a) in later {
            let i = self.args.ui_script[self.ui_script_at..]
                .iter()
                .position(|e| e.0 > at)
                .map_or(self.args.ui_script.len(), |i| i + self.ui_script_at);
            self.args.ui_script.insert(i, (at, a));
        }
        true
    }
}

/// iOS: the whole window (winit's inner size is the safe area); egui keeps its controls inside the safe area.
fn surface_size(window: &winit::window::Window) -> winit::dpi::PhysicalSize<u32> {
    if cfg!(target_os = "ios") {
        window.outer_size()
    } else {
        window.inner_size()
    }
}

fn save_opaque(gpu: &bsr_engine::gpu::Gpu, texture: &wgpu::Texture, path: &std::path::Path) {
    let rgba = gpu::read_bgra_texture(gpu, texture);
    let opaque: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = image::save_buffer(
        path,
        &opaque,
        texture.width(),
        texture.height(),
        image::ColorType::Rgba8,
    ) {
        eprintln!("{}: {e}", path.display());
    }
}

impl winit::application::ApplicationHandler for Shell {
    fn resumed(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_some() {
            // iOS: didBecomeActive again.
            #[cfg(target_os = "ios")]
            self.set_inactive(false);
            return;
        }
        let activate = self.args.activate.unwrap_or(!self.args.automated);
        #[allow(unused_mut)]
        let mut attrs = winit::window::Window::default_attributes()
            .with_title(format!("BeatLeader Replays {}", applog::version()))
            .with_active(activate)
            .with_visible(!self.args.hidden);
        // iOS: the whole screen, no status bar, every orientation (iPad multitasking resizes the window).
        #[cfg(not(target_os = "ios"))]
        {
            attrs = attrs.with_inner_size(winit::dpi::PhysicalSize::new(
                self.args.size.0,
                self.args.size.1,
            ));
        }
        #[cfg(target_os = "ios")]
        {
            use winit::platform::ios::{ValidOrientations, WindowAttributesExtIOS};
            attrs = attrs
                .with_prefers_status_bar_hidden(true)
                .with_prefers_home_indicator_hidden(true)
                .with_valid_orientations(ValidOrientations::LandscapeAndPortrait);
        }
        if let Some((x, y)) = self.args.pos {
            attrs = attrs.with_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        // Windows: the exe's icon resource 1 (build.rs).
        #[cfg(windows)]
        {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            if let Ok(icon) = winit::window::Icon::from_resource(1, None) {
                attrs = attrs
                    .with_window_icon(Some(icon.clone()))
                    .with_taskbar_icon(Some(icon));
            }
        }
        // Linux: the class / app id is the .desktop file's id (the dock takes its name and icon); X11 needs the icon too.
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            attrs = WindowAttributesExtX11::with_name(
                attrs,
                "com.beatleader.replay",
                "beatleader-replays",
            );
            attrs = WindowAttributesExtWayland::with_name(
                attrs,
                "com.beatleader.replay",
                "beatleader-replays",
            );
            if let Ok(img) =
                image::load_from_memory(include_bytes!("../../../web/assets/img/favicon-128.png"))
            {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                if let Ok(icon) = winit::window::Icon::from_rgba(rgba.into_raw(), w, h) {
                    attrs = attrs.with_window_icon(Some(icon));
                }
            }
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.error = Some(format!("window: {e}"));
                quit!(self, el);
                return;
            }
        };
        // iOS: winit has no scenes; the window is attached to the app's scene.
        #[cfg(target_os = "ios")]
        {
            platform::ios::attach_window(&window);
            platform::ios::watch_keyboard();
            // The page's `document.body.clientWidth > 600` at load.
            let s = window.outer_size();
            self.args.opts.wide = f64::from(s.width) / window.scale_factor() > 600.0;
        }
        self.scale = window.scale_factor();
        #[cfg(target_os = "linux")]
        platform::linux::set_portal_parent(&window);
        // Linux: Wayland's own clipboard, else X11's.
        #[cfg(target_os = "linux")]
        platform::linux::init_clipboard(&window);
        let wants_copy = self.args.read_swapchain
            || self
                .args
                .ui_script
                .iter()
                .any(|(_, a)| a.starts_with("uishot"));
        // macOS: hold the system's default Metal device first (the GPU switch), so wgpu's high-performance adapter is a
        // powered GPU the system keeps.
        #[cfg(target_os = "macos")]
        let default_device = gpu::hold_system_default_device();
        let mut present_modes = Vec::new();
        let result = gpu::open(
            Some(window.clone()),
            limits(&self.args),
            self.args.vulkan,
            self.args.dxc.as_deref(),
        )
        .and_then(|(g, s)| {
            let s = s.ok_or("no surface")?;
            let size = surface_size(&window);
            present_modes = s.get_capabilities(&g.adapter).present_modes;
            let mut config = gpu::surface_config(&g, &s, size.width, size.height)?;
            if wants_copy
                && s.get_capabilities(&g.adapter)
                    .usages
                    .contains(wgpu::TextureUsages::COPY_SRC)
            {
                config.usage |= wgpu::TextureUsages::COPY_SRC;
            }
            s.configure(&g.device, &config);
            apply_no_indirect(&self.args);
            let app = App::new(g, size.width, size.height, self.args.opts.clone())?;
            Ok((app, s, config))
        });
        match result {
            Ok((mut app, s, c)) => {
                app.present_text =
                    gpu::present_text(&present_modes, app.player.gpu().adapter.get_info().backend);
                println!(
                    "{}",
                    serde_json::json!({"event": "presentModes", "offered": format!("{present_modes:?}"), "vsync": app.vsync()})
                );
                self.present_modes = present_modes;
                // A driver reset or a GPU switched off or removed: redraw shows the crash box on a new device.
                let lost = self.gpu_lost.clone();
                app.player
                    .gpu()
                    .device
                    .set_device_lost_callback(move |reason, message| {
                        if let Ok(mut l) = lost.lock() {
                            l.get_or_insert_with(|| lost_reason(reason, &message));
                        }
                    });
                #[cfg(target_os = "macos")]
                {
                    let ours = gpu::metal_device_of(app.player.gpu());
                    if !gpu_device_event(&default_device, &ours) {
                        eprintln!("gpu: wgpu's Metal device is not the system's default one ({default_device:?} vs {ours:?})");
                    }
                    if let Some((_, registry)) = ours {
                        gpu::watch_device_removal(registry, self.gpu_lost.clone());
                    }
                }
                let lim = app.player.gpu().device.limits();
                println!(
                    "{}",
                    serde_json::json!({"event": "window", "adapter": app.player.adapter_info(), "size": [c.width, c.height], "scale": self.scale, "audio": format!("{:?}", self.args.opts.audio), "limits": {"maxTextureDimension2D": lim.max_texture_dimension_2d, "maxBindGroups": lim.max_bind_groups, "maxStorageBufferBindingSize": lim.max_storage_buffer_binding_size}, "defaultLimits": self.args.default_limits})
                );
                // What the adapter lacks of WebGPU (the iOS simulator's Metal lacks indirect draws among others).
                let dl = app.player.gpu().adapter.get_downlevel_capabilities();
                println!(
                    "{}",
                    serde_json::json!({"event": "gpuDownlevel", "missing": format!("{:?}", wgpu::DownlevelFlags::all() - dl.flags), "shaderModel": format!("{:?}", dl.shader_model), "features": format!("{:?}", app.player.gpu().device.features())})
                );
                let max_side = app.player.gpu().device.limits().max_texture_dimension_2d as usize;
                match ui::Ui::new(
                    &window,
                    &app.player.gpu().device,
                    gpu::SCENE_FORMAT,
                    max_side,
                ) {
                    Ok(mut u) => {
                        u.hidden = self.args.no_ui;
                        if self.args.ui_rects.is_some() {
                            ui::Ui::record_rects();
                        }
                        self.ui = Some(u);
                        println!(
                            "{}",
                            serde_json::json!({"event": "fonts", "fallbacks": ui::style::FALLBACKS.get()})
                        );
                    }
                    Err(e) => eprintln!("the UI: {e} (running without it)"),
                }
                // Registering media controls takes the media keys from the user's own player (macOS, MPRIS, iOS): automated
                // runs there register none unless --media-controls.
                let enabled = !(cfg!(target_os = "macos")
                    || cfg!(target_os = "linux")
                    || cfg!(target_os = "ios"))
                    || !self.args.automated
                    || self.args.media_controls;
                let m = media::Media::new(&window, enabled);
                println!(
                    "{}",
                    serde_json::json!({"event": "mediaControls", "available": m.available})
                );
                self.media = Some(m);
                self.app = Some(app);
                self.surface = Some(s);
                self.config = Some(c);
                window.request_redraw();
                self.window = Some(window);
                self.opened = std::time::Instant::now();
            }
            Err(e) => {
                self.error = Some(e);
                quit!(self, el);
            }
        }
    }

    fn window_event(
        &mut self,
        el: &winit::event_loop::ActiveEventLoop,
        _id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
        if self.lost_gpu.is_some() && self.args.ui_rects.is_some() {
            if let winit::event::WindowEvent::MouseInput { state, button, .. } = &event {
                println!(
                    "{}",
                    serde_json::json!({"event": "lostWindowInput", "state": format!("{state:?}"), "button": format!("{button:?}")})
                );
            }
        }
        // egui first.
        let taken = match (&mut self.ui, &self.window) {
            (Some(ui), Some(w)) => ui.on_event(w, &event),
            _ => false,
        };
        let ui_pointer = self.ui.as_ref().is_some_and(|u| u.wants_pointer());
        let ui_keys = self.ui.as_ref().is_some_and(|u| u.wants_keyboard());
        match event {
            WindowEvent::CloseRequested => quit!(self, el),
            WindowEvent::Resized(size) => {
                if let (Some(app), Some(s), Some(c)) = (&self.app, &self.surface, &mut self.config)
                {
                    c.width = size.width.max(1);
                    c.height = size.height.max(1);
                    s.configure(&app.player.gpu().device, c);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => self.scale = scale_factor,
            WindowEvent::Occluded(o) => {
                if o != self.occluded {
                    self.occluded = o;
                    println!(
                        "{}",
                        serde_json::json!({"event": "occluded", "on": o, "parked": o && !self.no_park})
                    );
                    if !o {
                        self.no_image = 0;
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Focused(false) => {
                if let Some(app) = &mut self.app {
                    app.cameras.blur();
                    if app.settings.truthy("pauseOnUnfocus") && app.audio.clock.playing {
                        app.toggle_play();
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key {
                    let pressed = event.state == ElementState::Pressed;
                    // winit's synthetic press is a key held while the window regained focus: pressed in another window
                    // (the Esc that closed a file dialog).
                    if is_synthetic && pressed {
                        return;
                    }
                    // Releases always reach the camera (a held W ends even if a field took the focus). A focused panel
                    // control takes every key but Esc, the F keys and Ctrl combinations.
                    let ctrl = self.modifiers.control_key()
                        || (cfg!(target_os = "macos") && self.modifiers.super_key());
                    let ui_keys =
                        ui_keys || self.ui.as_ref().is_some_and(|u| u.wants_key(code, ctrl));
                    if !ui_keys || !pressed {
                        self.key(code, pressed);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                // CSS px, as the page's clientX / clientY.
                self.cursor = (position.x / self.scale, position.y / self.scale);
                let view = self.config.as_ref().map_or((0.0, 0.0), |c| {
                    (c.width as f64 / self.scale, c.height as f64 / self.scale)
                });
                if let Some(app) = &mut self.app {
                    app.cameras.mouse_move(self.cursor.0, self.cursor.1);
                    app.hover_restart(self.cursor.0, self.cursor.1, view.0, view.1);
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let view = self.config.as_ref().map_or((0.0, 0.0), |c| {
                    (c.width as f64 / self.scale, c.height as f64 / self.scale)
                });
                if let Some(app) = &mut self.app {
                    if state == ElementState::Pressed {
                        if !ui_pointer
                            && !taken
                            && app.restart_button_at(self.cursor.0, self.cursor.1, view.0, view.1)
                        {
                            app.restart();
                        } else if !ui_pointer && !taken {
                            app.cameras.mouse_down(0, self.cursor.0, self.cursor.1);
                        }
                    } else {
                        app.cameras.mouse_up();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !ui_pointer => {
                // The map view takes the wheel first; a winit line is the page's 100 px.
                let shift = self.modifiers.shift_key();
                let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
                let wheel = match delta {
                    MouseScrollDelta::LineDelta(x, y) => bsr_shell::mapview::Wheel {
                        delta_y: -(y as f64) * 100.0,
                        delta_x: -(x as f64) * 100.0,
                        shift,
                        mode: 0,
                    },
                    MouseScrollDelta::PixelDelta(p) => bsr_shell::mapview::Wheel {
                        delta_y: -p.y / self.scale,
                        delta_x: -p.x / self.scale,
                        shift,
                        mode: 0,
                    },
                };
                if self
                    .app
                    .as_mut()
                    .is_some_and(|a| a.map_view_wheel(wheel, ctrl))
                {
                    return;
                }
                // deltaY / 356 s times the speed (Shift: / 4000).
                if let Some(app) = &mut self.app {
                    if app.settings.truthy("wheelSeek") && !ctrl {
                        let dy = match delta {
                            MouseScrollDelta::LineDelta(_, y) => -(y as f64) * 100.0,
                            MouseScrollDelta::PixelDelta(p) => -p.y / self.scale,
                        };
                        let shift = self.modifiers.shift_key();
                        let speed = app.base_speed().max(0.01);
                        let t = app.current_time();
                        app.seek(t - dy / if shift { 4000.0 } else { 356.0 } * speed);
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } if !ui_pointer => {
                if let (Some(ui), true) =
                    (&mut self.ui, self.app.as_ref().is_some_and(App::has_load))
                {
                    ui.ctx_menu = Some(egui::pos2(self.cursor.0 as f32, self.cursor.1 as f32));
                }
            }
            WindowEvent::HoveredFile(_) => {
                if let Some(ui) = &mut self.ui {
                    ui.drop_hover = true;
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(ui) = &mut self.ui {
                    ui.drop_hover = false;
                }
            }
            // One event per file: the next frame opens them together.
            WindowEvent::DroppedFile(path) => {
                if let Some(ui) = &mut self.ui {
                    ui.drop_hover = false;
                }
                self.dropped.push(path);
            }
            WindowEvent::RedrawRequested => {
                self.redraw_events += 1;
                self.redraw(el);
            }
            #[cfg(target_os = "ios")]
            WindowEvent::Touch(t) => self.touch(&t),
            _ => {}
        }
    }

    /// iOS: willResignActive.
    fn suspended(&mut self, _el: &winit::event_loop::ActiveEventLoop) {
        #[cfg(target_os = "ios")]
        self.set_inactive(true);
    }

    /// iOS: drops what can be made again.
    fn memory_warning(&mut self, _el: &winit::event_loop::ActiveEventLoop) {
        #[cfg(target_os = "ios")]
        {
            let before = platform::ios::phys_footprint_mb();
            let textures = self.ui.as_mut().map_or(0, ui::Ui::memory_warning);
            println!(
                "{}",
                serde_json::json!({"event": "memoryWarning", "footprintMB": before, "uiTextures": textures, "availableMB": platform::ios::available_memory_mb()})
            );
        }
    }

    /// Paces the parked loop's logic and the unsynced frames.
    fn about_to_wait(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        // The loop never ends on iOS: the report, then the process ends.
        #[cfg(target_os = "ios")]
        if self.quit {
            if let Some(app) = &mut self.app {
                finish(app, &self.args);
            }
            if let Some(e) = &self.error {
                eprintln!("bsr-app: {e}");
            }
            std::process::exit(if self.error.is_some() { 1 } else { 0 });
        }
        // iOS inactive: the loop sleeps; links and files wait too.
        #[cfg(target_os = "ios")]
        {
            if self.inactive {
                el.set_control_flow(winit::event_loop::ControlFlow::Wait);
                self.loop_event();
                return;
            }
            self.audio_pause();
        }
        #[allow(unused_mut)]
        let mut minimized = self
            .window
            .as_ref()
            .and_then(|w| w.is_minimized())
            .unwrap_or(false);
        // Linux: X11 sends no Occluded for an unmapped window.
        #[cfg(target_os = "linux")]
        if !self.no_park && self.window.as_ref().and_then(|w| w.is_visible()) == Some(false) {
            minimized = true;
        }
        if minimized != self.minimized {
            self.minimized = minimized;
            println!(
                "{}",
                serde_json::json!({"event": "minimized", "on": minimized})
            );
            if !minimized {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
        }
        // macOS: Finder's Open With, `open -a`.
        let opened = platform::take_opened_files();
        if !opened.is_empty() {
            self.dropped.extend(opened);
        }
        self.take_requests();
        // A hidden Mac window without vsync otherwise spins at ~750 frames a second.
        if minimized || self.parked(true) {
            self.hidden_tick(el);
            let mut until = self.hidden_next;
            if !minimized && !self.occluded {
                if std::time::Instant::now() >= self.retry_at {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                } else {
                    until = until.min(self.retry_at);
                }
            }
            el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(until));
        } else if let Some(due) = self.frame_due {
            if std::time::Instant::now() >= due {
                self.frame_due = None;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
                el.set_control_flow(winit::event_loop::ControlFlow::Poll);
            } else {
                el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(due));
            }
        } else {
            el.set_control_flow(winit::event_loop::ControlFlow::Poll);
            // iOS draws here once per run loop pass (paced by Fifo): winit 0.30's request_redraw is setNeedsDisplay, whose
            // drawRect: comes inside Core Animation's commit where a further request is dropped (one frame, then none).
            #[cfg(target_os = "ios")]
            if self.window.is_some() && !self.quit {
                self.pumped += 1;
                self.redraw(el);
            }
        }
        self.loop_event();
    }
}

fn run_window(args: Args) -> Result<(), String> {
    #[cfg(not(target_os = "macos"))]
    let event_loop = winit::event_loop::EventLoop::new().map_err(|e| e.to_string())?;
    // macOS: winit activates the app at launch unless told not to; automated runs get no Dock icon or menu bar either.
    #[cfg(target_os = "macos")]
    let event_loop = {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        let activate = args.activate.unwrap_or(!args.automated);
        let mut builder = winit::event_loop::EventLoop::builder();
        builder.with_activate_ignoring_other_apps(activate);
        if args.automated && !activate {
            builder.with_activation_policy(ActivationPolicy::Accessory);
        }
        builder.build().map_err(|e| e.to_string())?
    };
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    // macOS: Finder's Open With and double-clicked files.
    platform::install_open_documents();
    let no_park = args.no_park;
    let pending_files = args.initial_files.clone();
    let mut shell = Shell {
        pending_files,
        pending_at: std::time::Instant::now(),
        args,
        app: None,
        ui: None,
        window: None,
        surface: None,
        config: None,
        error: None,
        modifiers: Default::default(),
        scale: 1.0,
        cursor: (0.0, 0.0),
        swapchain_reads: 0,
        opened: std::time::Instant::now(),
        ui_script_at: 0,
        ui_shot: None,
        dropped: Vec::new(),
        crashed: false,
        minimized: false,
        hidden_next: std::time::Instant::now(),
        occluded: false,
        no_image: 0,
        retry_at: std::time::Instant::now(),
        no_park,
        loop_counts: [0, 0],
        loop_since: std::time::Instant::now(),
        rects_written: None,
        media: None,
        present_modes: Vec::new(),
        gpu_lost: Arc::new(std::sync::Mutex::new(None)),
        lost_gpu: None,
        destroyed: false,
        frame_started: std::time::Instant::now(),
        frame_due: None,
        quit: false,
        redraw_events: 0,
        pumped: 0,
        scene_touches: Vec::new(),
        inactive: false,
    };
    event_loop.run_app(&mut shell).map_err(|e| e.to_string())?;
    // Wayland: the clipboard's worker must end while winit's display is still there.
    #[cfg(target_os = "linux")]
    platform::linux::drop_clipboard();
    if let Some(e) = shell.error.take() {
        return Err(e);
    }
    if let Some(app) = &mut shell.app {
        finish(app, &shell.args);
    }
    Ok(())
}

fn main() {
    app::PROCESS_START.get_or_init(std::time::Instant::now);
    applog::init();
    install_panic_hook();
    // The app decodes Vivify's VideoPlayer clips, so the engine makes their RenderTextures (off by default natively).
    bsr_engine::vivify_video::set_video_targets(true);
    #[cfg(feature = "libm-math")]
    println!(
        "{}",
        serde_json::json!({"event": "libmMath", "linked": libm_math::check()})
    );
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("bsr-app: {e}");
            std::process::exit(2);
        }
    };
    if let Some(cmd) = args.assoc_cmd.clone() {
        std::process::exit(assoc::command(&cmd, args.instance_name.as_deref()));
    }
    // One running app per user; macOS (LaunchServices) and iOS (one process) do it themselves.
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    if !args.new_instance
        && !args.offscreen
        && !args.dump_settings
        && (args.instance_name.is_some() || !args.automated)
    {
        match instance::claim(
            args.instance_name.as_deref(),
            &args.requests,
            args.forwardable,
        ) {
            instance::Claim::Primary => println!(
                "{}",
                serde_json::json!({"event": "instance", "primary": true, "name": args.instance_name})
            ),
            instance::Claim::Forwarded(pid) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "instance", "forwardedTo": pid, "requests": args.requests.len().max(1), "name": args.instance_name})
                );
                return;
            }
            instance::Claim::Alone(why) => println!(
                "{}",
                serde_json::json!({"event": "instance", "alone": why, "name": args.instance_name})
            ),
        }
    }
    if !args.dump_settings {
        println!(
            "{}",
            serde_json::json!({"event": "shaderCompiler", "dxc": args.dxc, "vulkan": args.vulkan})
        );
    }
    let r = if args.offscreen || args.dump_settings {
        run_offscreen(args)
    } else {
        run_window(args)
    };
    if let Err(e) = r {
        eprintln!("bsr-app: {e}");
        std::process::exit(1);
    }
}
