use std::path::PathBuf;

use bsr_shell_core::query::{self, Params};
use bsr_shell_play::camera::CameraParams;

use super::switches::parse_timed_entries;
use super::Launch;
use crate::audio::OutputKind;
use crate::integration::requests::Request;
use crate::load::{self, PreviewMap, Source};
use crate::platform::TRAITS;

pub(super) struct PageInput {
    pub(super) text: Option<String>,
    /// Unknown switches: --id, --hash, --difficulty, --time, --jd, ...
    pub(super) parameters: Vec<(String, String)>,
    pub(super) map: Option<String>,
    pub(super) bsor: Option<String>,
    pub(super) folder: Option<PathBuf>,
    pub(super) pass_through: bool,
}

pub(super) fn apply(launch: &mut Launch, input: PageInput) -> Result<(), String> {
    let PageInput {
        mut text,
        parameters,
        map,
        bsor,
        folder,
        pass_through,
    } = input;
    take_bare_request(launch, &mut text);
    let plain = map.is_none() && bsor.is_none() && folder.is_none() && parameters.is_empty();
    launch.forwardable = plain
        && (text.is_none()
            || launch
                .requests
                .iter()
                .any(|r| matches!(r, Request::Files(_))));
    let mut params = link_parameters(launch);
    let mut source = match (map, bsor, folder) {
        (Some(map), Some(bsor), _) => Some(Source::Files { map, bsor }),
        (_, _, Some(folder)) => Some(Source::preview(PreviewMap::Folder(folder))),
        _ => None,
    };
    if let Some(text) = &text {
        source = load::source_of_text(text, None, &mut params)?;
    }
    for (key, value) in parameters {
        params.set(&key, &value);
    }
    if source.is_none() {
        source = query::load_of(&params)
            .map(Source::from_query)
            .transpose()?;
    }
    if let Some(Source::Preview {
        mode,
        difficulty,
        pass_through: preview_pass_through,
        ..
    }) = &mut source
    {
        if mode.is_none() {
            *mode = params.get("mode").map(str::to_owned);
        }
        if difficulty.is_none() {
            *difficulty = params.get("difficulty").map(str::to_owned);
        }
        *preview_pass_through = pass_through;
    }
    apply_query(launch, &params);
    // A launch by the system carries no arguments: BSR_AUDIO / BSR_UI_SCRIPT come from launchd's environment.
    if TRAITS.reads_launch_environment && std::env::args().len() <= 1 {
        if std::env::var("BSR_AUDIO").as_deref() == Ok("null") {
            launch.opts.audio = Some(OutputKind::Null);
        }
        if let Ok(script) = std::env::var("BSR_UI_SCRIPT") {
            launch.ui_script = parse_timed_entries(&script)?.0;
            launch.automated = true;
        }
    }
    if launch.no_indirect_draws && !launch.automated && !launch.offscreen && !cfg!(debug_assertions)
    {
        return Err("--no-indirect-draws is for proof runs only (with --offscreen, --t, --poses, --ui-script ...)".into());
    }
    if launch.opts.audio.is_none() {
        launch.opts.audio = Some(if launch.automated || launch.offscreen {
            OutputKind::Null
        } else {
            OutputKind::Device
        });
    }
    apply_late_query(launch, &params);
    launch.opts.source = source;
    launch.opts.interactive = !launch.automated;
    launch.opts.instance_name = launch.instance_name.clone();
    // The page's `document.body.clientWidth > 600`.
    launch.opts.wide = launch.size.0 > 600;
    Ok(())
}

/// A bare link counts as --url, a bare playlist file as --open. Launches with a link, files or nothing at all take part
/// in the single instance.
fn take_bare_request(launch: &mut Launch, text: &mut Option<String>) {
    let Some(bare) = text.clone() else {
        return;
    };
    if crate::integration::deeplink::is_link(&bare) {
        launch.requests.push(Request::Url(bare));
        *text = None;
    } else if let Some(path) = crate::integration::requests::local_path(&bare) {
        let playlist = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            e.eq_ignore_ascii_case("bplist") || e.eq_ignore_ascii_case("bsorlist")
        });
        if playlist {
            launch.initial_files.push(path.clone());
            *text = None;
        }
        launch.requests.push(Request::Files(vec![path]));
    }
}

/// The first link's whitelisted parameters become the page query; a refusal is shown once the window is up.
fn link_parameters(launch: &mut Launch) -> Params {
    let Some(link) = launch.requests.iter().find_map(|r| match r {
        Request::Url(link) => Some(link),
        _ => None,
    }) else {
        return Params::default();
    };
    let packs = crate::data::Data::new(None, bsr_pack::PackTextures::Bc);
    match crate::integration::deeplink::parse(link, &|p| packs.has_pack(p)) {
        Ok(parsed) => {
            println!(
                "{}",
                serde_json::json!({"event": "deepLink", "from": "commandLine", "params": parsed.params.to_query(), "dropped": parsed.dropped})
            );
            parsed.params
        }
        Err(reason) => {
            println!(
                "{}",
                serde_json::json!({"event": "deepLinkRefused", "from": "commandLine", "reason": reason, "link": crate::integration::requests::link_for_log(link)})
            );
            launch.opts.link_refused = Some(reason);
            Params::default()
        }
    }
}

fn non_empty(params: &Params, key: &str) -> Option<String> {
    params.get(key).filter(|v| !v.is_empty()).map(str::to_owned)
}

fn apply_query(launch: &mut Launch, params: &Params) {
    let opts = &mut launch.opts;
    if let Some(t) = params.get("t").and_then(|t| t.parse().ok()) {
        opts.held = Some(t);
        launch.automated = true;
    }
    if let Some(ms) = params.get("time").and_then(|t| t.parse::<f64>().ok()) {
        opts.start_time = ms / 1000.0;
        opts.time_param = true;
    }
    opts.whole = params.get("whole") == Some("1");
    opts.no_mirror = params.get("mirror") == Some("0");
    opts.no_vivify = params.get("vivify") == Some("0");
    opts.no_swap = params.get("swap") == Some("0");
    opts.watch_poll = params.get("watch") == Some("poll");
    opts.diag = params.get("diag").is_some_and(|d| !d.is_empty());
    if params.get("gpuLimits") == Some("default") {
        launch.default_limits = true;
    }
    opts.draw_bundles = params.get("bundles").map(|b| b != "0");
    opts.cinema_video = non_empty(params, "cinemaVideo");
    opts.cinema_yt = non_empty(params, "cinemaYt");
    opts.cinema_proxy = non_empty(params, "cinemaProxy");
    // Percent, 0..200.
    opts.speed = params
        .get("speed")
        .map(bsr_shell_core::number::js_parse_float)
        .filter(|s| (0.0..=200.0).contains(s));
    if params.get("gameSettings") == Some("1") {
        opts.game_settings = true;
    }
    if let Some(fps) = params.get("bench").and_then(|b| b.parse::<f64>().ok()) {
        opts.bench = Some(if fps > 0.0 { fps } else { 60.0 });
        launch.automated = true;
    }
    if let Some(end) = params.get("benchEnd").and_then(|b| b.parse::<f64>().ok()) {
        opts.bench_end = Some(end);
    }
    // A bench sweep holds the song like ?t=, from ?time=.
    if opts.bench.is_some() {
        opts.game_settings = true;
        if opts.held.is_none() {
            opts.held = Some(opts.start_time);
        }
    }
}

fn apply_late_query(launch: &mut Launch, params: &Params) {
    let opts = &mut launch.opts;
    opts.jd = bsr_shell_play::settings_apply::query_jd(params.get("jd"));
    opts.playlist = params
        .get("playlist")
        .and_then(bsr_shell_core::query::parse_playlist_id);
    // Only next to a replay.
    opts.env = params
        .get("env")
        .filter(|e| {
            !e.is_empty()
                && ["scoreId", "link", "map", "playlist"]
                    .iter()
                    .any(|k| params.get(k).is_some())
        })
        .map(str::to_owned);
    opts.hsv_config = params.get("hsvConfig").and_then(hsv_config_id);
    opts.reesetup = params.get("reesetup").map(str::to_owned);
    opts.reesaber = params.get("reesaber").map(str::to_owned);
    opts.camera = CameraParams::from_query(params);
    opts.view = query::view_of(params);
    opts.live_socket = params.get("liveSocket").map(str::to_owned);
    opts.live_as = params.get("as").map(str::to_owned);
    opts.live_delay = params
        .get("liveDelay")
        .map(bsr_shell_core::number::js_parse_float);
}

/// An id, a ?hsvConfig= link or a /hsvconfig/<id> URL.
fn hsv_config_id(text: &str) -> Option<String> {
    let text = text.trim();
    if !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit()) {
        return Some(text.to_owned());
    }
    let lower = text.to_ascii_lowercase();
    let digits_after = |key: &str| {
        lower
            .find(key)
            .map(|at| {
                text[at + key.len()..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
            .filter(|d| !d.is_empty())
    };
    digits_after("hsvconfig=").or_else(|| digits_after("/hsvconfig/"))
}
