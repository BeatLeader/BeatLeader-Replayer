use bsr_shell_play::ending::{self, Countdown, EndAction};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub enum PlaybackEnd {
    Loop,
    Finish,
}

#[wasm_bindgen]
pub fn playback_end(
    t: f64,
    duration: f64,
    fail_time: f64,
    playing: bool,
    loop_replays: bool,
) -> Option<PlaybackEnd> {
    ending::end_action(t, duration, fail_time, playing, loop_replays).map(|end| match end {
        EndAction::Loop => PlaybackEnd::Loop,
        EndAction::Finish => PlaybackEnd::Finish,
    })
}

#[wasm_bindgen]
pub fn random_score_url(api_url: &str, setting: Option<String>, fallback: bool) -> String {
    let source = if fallback {
        ending::EVERYONE
    } else {
        ending::random_source(setting.as_deref())
    };
    ending::random_score_url(api_url, source)
}

#[wasm_bindgen]
pub fn random_due(
    loaded: bool,
    t: f64,
    duration: f64,
    autoplay: bool,
    loop_replays: bool,
    canceled: bool,
    playlist_active: bool,
) -> bool {
    ending::random_due(
        loaded,
        t,
        duration,
        autoplay,
        loop_replays,
        canceled,
        playlist_active,
    )
}

#[wasm_bindgen(getter_with_clone)]
pub struct RandomScoreInfo {
    pub id: String,
    pub cover: String,
    pub song: String,
    pub player: String,
}

#[wasm_bindgen]
pub fn random_score(json: &str) -> Option<RandomScoreInfo> {
    ending::RandomScore::parse(json).map(|s| RandomScoreInfo {
        id: s.id,
        cover: s.cover,
        song: s.song,
        player: s.player,
    })
}

#[wasm_bindgen]
#[derive(Default)]
pub struct RandomCountdown(Countdown);

#[wasm_bindgen]
impl RandomCountdown {
    #[wasm_bindgen(constructor)]
    pub fn new() -> RandomCountdown {
        RandomCountdown::default()
    }

    #[wasm_bindgen(getter)]
    pub fn running(&self) -> bool {
        self.0.running()
    }

    #[wasm_bindgen(getter)]
    pub fn text(&self) -> String {
        self.0.text.clone()
    }

    pub fn start(&mut self) {
        self.0.start();
    }

    pub fn restart_seconds(&mut self) {
        self.0.restart_seconds();
    }

    pub fn stop(&mut self) {
        self.0.stop();
    }

    pub fn tick(&mut self) -> bool {
        self.0.tick()
    }
}
