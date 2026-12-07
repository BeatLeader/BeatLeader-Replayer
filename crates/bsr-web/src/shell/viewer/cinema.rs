use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_play::cinema::{
    self, Act, DebugParams, Element, FrameIn, ScreenOptions, Source, Still, VideoSync,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn cinema_config(bytes: &[u8]) -> Result<Option<String>, JsValue> {
    let config = cinema::parse_config(bytes).map_err(|e| JsValue::from_str(&e))?;
    Ok(config.map(|config| config.stringify()))
}

#[wasm_bindgen]
pub fn cinema_scene(config: &str, map_scene: &str, overrides: bool, big_mirror: bool) -> String {
    cinema::cinema_scene(&parse_or_null(config), map_scene, overrides, big_mirror)
}

#[wasm_bindgen]
pub fn cinema_color_correction(config: &str) -> String {
    cinema::color_correction(&parse_or_null(config))
        .map_or_else(|| "null".into(), |cc| cc.stringify())
}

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
    let correction = parse_or_null(correction);
    let options = ScreenOptions {
        curved,
        transparent,
        roundness,
    };
    let correction = Some(&correction).filter(|cc| **cc != Json::Null);
    cinema::screen_of(&parse_or_null(config), scene, aspect, correction, options).stringify()
}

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
    let sources = cinema::sources_with(
        &parse_or_null(config),
        local,
        &parse_or_null(quality),
        &debug,
    )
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

#[wasm_bindgen]
pub fn cinema_user_offset(offsets: &str, hash: Option<String>) -> f64 {
    cinema::user_offset(&parse_or_null(offsets), hash.as_deref())
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum CinemaStill {
    Off = 0,
    Loading = 1,
    Missing = 2,
    Image = 3,
}

#[wasm_bindgen]
pub struct CinemaSync {
    config: Json,
    youtube: bool,
    sync: VideoSync,
}

#[wasm_bindgen]
impl CinemaSync {
    #[wasm_bindgen(constructor)]
    pub fn new(config: &str, youtube: bool, now: f64) -> CinemaSync {
        CinemaSync {
            config: parse_or_null(config),
            youtube,
            sync: VideoSync::new(now),
        }
    }

    pub fn reopened(&mut self) {
        self.sync.reopened();
    }

    pub fn aspect(&self) -> Option<f64> {
        self.sync.aspect
    }

    pub fn duration(&self, source: f64, broken: bool) -> f64 {
        cinema::duration_of(&self.config, source, broken)
    }

    /// `buffered`: readyState >= HAVE_FUTURE_DATA.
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
            time: t,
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
