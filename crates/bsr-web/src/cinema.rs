//! site/src/app/cinema.ts's rules: bsr-shell-play's cinema (BeatSaberTheater's config, scene, screen, sources and the
//! video's sync to the song).

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::cinema::{
    self, Act, DebugParams, Element, FrameIn, ScreenOptions, Source, Still, VideoSync,
};
use wasm_bindgen::prelude::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

/// The config file's JSON text, null when it is no object; throws when it does not read.
#[wasm_bindgen]
pub fn cinema_config(bytes: &[u8]) -> Result<Option<String>, JsValue> {
    let config = cinema::parse_config(bytes).map_err(|e| JsValue::from_str(&e))?;
    Ok(config.map(|config| config.stringify()))
}

/// The scene the replay plays in for the config (`overrides`: Environment overrides, `big_mirror`: Force Big Mirror).
#[wasm_bindgen]
pub fn cinema_scene(config: &str, map_scene: &str, overrides: bool, big_mirror: bool) -> String {
    cinema::cinema_scene(&parse(config), map_scene, overrides, big_mirror)
}

/// The config's colour correction, clamped (null: none).
#[wasm_bindgen]
pub fn cinema_color_correction(config: &str) -> String {
    cinema::color_correction(&parse(config)).map_or_else(|| "null".into(), |cc| cc.stringify())
}

/// The screen for bsr_engine::cinema (Player.set_cinema_screen's JSON) in `scene` at `aspect`; `correction`: the
/// colour correction's JSON; `roundness` 0..1.
#[wasm_bindgen]
pub fn cinema_screen(
    config: &str,
    scene: &str,
    aspect: f64,
    correction: &str,
    curved: bool,
    transparent: bool,
    roundness: f64,
) -> String {
    let correction = parse(correction);
    let options = ScreenOptions {
        curved,
        transparent,
        roundness,
    };
    let correction = Some(&correction).filter(|cc| **cc != Json::Null);
    cinema::screen_of(&parse(config), scene, aspect, correction, options).stringify()
}

/// The videos to try in order: [{kind: 'local', names}, {kind: 'youtube', id, url}, {kind: 'file', url}]; `local`: the
/// map is a local folder; `quality`: the setting's JSON; the debug params ?cinemaVideo (resolved), ?cinemaYt,
/// ?cinemaProxy.
#[wasm_bindgen]
pub fn cinema_sources(
    config: &str,
    local: bool,
    quality: &str,
    video: Option<String>,
    youtube_id: Option<String>,
    proxy: Option<String>,
) -> String {
    let debug = DebugParams {
        video,
        youtube_id,
        proxy,
    };
    let text = |kind: &str| ("kind".to_owned(), Json::str(kind));
    let sources = cinema::sources_with(&parse(config), local, &parse(quality), &debug)
        .into_iter()
        .map(|source| match source {
            Source::Local(names) => Json::Obj(vec![
                text("local"),
                (
                    "names".into(),
                    Json::Arr(names.into_iter().map(Json::Str).collect()),
                ),
            ]),
            Source::Youtube { id, url } => Json::Obj(vec![
                text("youtube"),
                ("id".into(), Json::Str(id)),
                ("url".into(), Json::Str(url)),
            ]),
            Source::File(url) => Json::Obj(vec![text("file"), ("url".into(), Json::Str(url))]),
        })
        .collect();
    Json::Arr(sources).stringify()
}

/// The viewer's own offset (ms) of the map `hash` (none: 0) from the setting cinemaOffsets' JSON.
#[wasm_bindgen]
pub fn cinema_user_offset(offsets: &str, hash: Option<String>) -> f64 {
    cinema::user_offset(&parse(offsets), hash.as_deref())
}

/// The still before the first frame: none yet, loading, none to be had, or an image of `aspect`.
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum CinemaStill {
    Off = 0,
    Loading = 1,
    Missing = 2,
    Image = 3,
}

/// The playing video's sync to the song, frame by frame: the screen's aspect, the fade, the element's play, pause,
/// seeks and rate.
#[wasm_bindgen]
pub struct CinemaSync {
    config: Json,
    youtube: bool,
    sync: VideoSync,
}

#[wasm_bindgen]
impl CinemaSync {
    /// `config`: the config's JSON; `youtube`: the video is a YouTube one; `now`: ms.
    #[wasm_bindgen(constructor)]
    pub fn new(config: &str, youtube: bool, now: f64) -> CinemaSync {
        CinemaSync {
            config: parse(config),
            youtube,
            sync: VideoSync::new(now),
        }
    }

    /// The video's element was made anew (a retry).
    pub fn reopened(&mut self) {
        self.sync.reopened();
    }

    /// The screen's aspect, once placed.
    pub fn aspect(&self) -> Option<f64> {
        self.sync.aspect
    }

    /// The video's length: the element's (`broken`: it has none), else the config's duration.
    pub fn duration(&self, source: f64, broken: bool) -> f64 {
        cinema::duration_of(&self.config, source, broken)
    }

    /// One animation frame at song time `t` (s) and wall time `now` (ms). `broken`: the element failed and waits for
    /// its retry; `source_aspect`: the element's, once known; `still` and `still_aspect`: the thumbnail; `cropped`: the
    /// aspect the engine's still was cropped to; `framed`: a video frame was copied. The element: `ready` (metadata),
    /// `element_playing`, `seeking`, `ended`, `buffered` (readyState >= 3), `preload_auto`, `time`. Returns {placed
    /// (an aspect to place the screen at, null), wantFrames, wantStill, stillShown, brightness, target, acts: [[name,
    /// value]]}.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        t: f64,
        playing: bool,
        speed: f64,
        now: f64,
        broken: bool,
        source_aspect: Option<f64>,
        still: CinemaStill,
        still_aspect: f64,
        cropped: Option<f64>,
        engine_still_ready: bool,
        framed: bool,
        duration: f64,
        user_ms: f64,
        ready: bool,
        element_playing: bool,
        seeking: bool,
        ended: bool,
        buffered: bool,
        preload_auto: bool,
        time: f64,
    ) -> String {
        let still = match still {
            CinemaStill::Off => Still::Off,
            CinemaStill::Loading => Still::Loading,
            CinemaStill::Missing => Still::None,
            CinemaStill::Image => Still::Image(still_aspect),
        };
        let mut input = FrameIn {
            t,
            playing,
            speed,
            now,
            broken,
            aspect: source_aspect,
            still,
            still_ready: false,
            framed,
            duration,
            user_ms,
            element: Element {
                youtube: self.youtube,
                ready,
                playing: element_playing,
                seeking,
                ended,
                buffered,
                preload_auto,
                time,
            },
        };
        // the engine's still counts for the aspect this frame places
        let aspect = self.sync.aspect_of(&input).or(self.sync.aspect);
        input.still_ready = engine_still_ready && cropped.is_some() && cropped == aspect;
        let out = self.sync.frame(&self.config, self.youtube, &input);
        let acts = out
            .acts
            .iter()
            .map(|act| {
                let (name, value) = match act {
                    Act::PreloadAuto => ("preloadAuto", Json::Null),
                    Act::Play => ("play", Json::Null),
                    Act::Pause => ("pause", Json::Null),
                    Act::Seek(t) => ("seek", Json::Num(*t)),
                    Act::Rate(rate) => ("rate", Json::Num(*rate)),
                };
                Json::Arr(vec![Json::str(name), value])
            })
            .collect();
        let number = |value: f64| {
            if value.is_finite() {
                Json::Num(value)
            } else {
                Json::Null
            }
        };
        Json::Obj(vec![
            ("placed".into(), out.placed.map_or(Json::Null, Json::Num)),
            ("wantFrames".into(), Json::Bool(out.want_frames)),
            ("wantStill".into(), Json::Bool(out.want_still)),
            ("stillShown".into(), Json::Bool(out.still_shown)),
            ("brightness".into(), number(out.brightness)),
            ("target".into(), number(out.target)),
            ("acts".into(), Json::Arr(acts)),
        ])
        .stringify()
    }
}
