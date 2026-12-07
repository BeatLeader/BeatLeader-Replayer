//! The chrome's playback rules: bsr-shell-play's timeline (times, the accuracy graph, the hover label), speed, skip,
//! ending (loop / finish, the random replay) and hotkeys.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_parse_float;
use bsr_shell_play::ending::{self, Countdown, EndAction};
use bsr_shell_play::hotkeys::{self, Hotkey, Key, Notice};
use bsr_shell_play::skip::{IntroSkip, SkipFrame};
use bsr_shell_play::speed::{self, SlowMo, Speed};
use bsr_shell_play::timeline::{self, NextNote, TimelineData};
use wasm_bindgen::prelude::*;

fn settings_of(json: &str) -> Json {
    bsr_shell_core::json::parse(json).unwrap_or(Json::Null)
}

/// '1:01', '4:03:59'; `precise` adds the milliseconds.
#[wasm_bindgen]
pub fn format_seconds(time: f64, precise: bool) -> String {
    timeline::format_seconds(time, precise)
}

/// The bar's song length: '-:--' while unknown.
#[wasm_bindgen]
pub fn format_duration(duration: f64) -> String {
    timeline::duration_text(duration)
}

#[wasm_bindgen(getter_with_clone)]
pub struct BufferedPart {
    pub fraction: f64,
    pub title: String,
}

/// The timeline's buffered part: `frames` / `song` how far the replay frames received and the decoded song reach
/// (Infinity: all in); undefined when everything is in.
#[wasm_bindgen]
pub fn timeline_buffered(frames: f64, song: f64, duration: f64) -> Option<BufferedPart> {
    let reach = |s: f64| (s != f64::INFINITY).then_some(s);
    timeline::buffered(reach(frames), reach(song), duration)
        .map(|(fraction, title)| BufferedPart { fraction, title })
}

/// A map view bookmark's title.
#[wasm_bindgen]
pub fn bookmark_title(name: &str, beat: f64, time: f64) -> String {
    timeline::bookmark_title(name, beat, time)
}

/// Where a wheel event over the timeline or the scene seeks to.
#[wasm_bindgen]
pub fn wheel_seek_time(t: f64, delta_y: f64, delta_x: f64, shift: bool, speed: f64) -> f64 {
    timeline::wheel_seek_time(t, delta_y, delta_x, shift, speed)
}

/// Player.timeline()'s accuracy graph and markers.
#[wasm_bindgen]
pub struct TimelineGraphData(TimelineData);

#[wasm_bindgen]
impl TimelineGraphData {
    /// Undefined without its accuracy list (no session yet).
    pub fn parse(json: &str) -> Option<TimelineGraphData> {
        TimelineData::parse(json).map(TimelineGraphData)
    }

    /// [time, accuracy %] per note, flat.
    pub fn notes(&self) -> Vec<f64> {
        self.0.notes.iter().flatten().copied().collect()
    }

    /// The accuracy span shown, [lo, hi] %.
    pub fn range(&self) -> Vec<f64> {
        self.0.range.to_vec()
    }

    /// The grid lines' accuracies (%), with [`TimelineGraphData::grid_labels`].
    pub fn grid_values(&self) -> Vec<f64> {
        timeline::grid_lines(self.0.range)
            .into_iter()
            .map(|(v, _)| v)
            .collect()
    }

    pub fn grid_labels(&self) -> Vec<String> {
        timeline::grid_lines(self.0.range)
            .into_iter()
            .map(|(_, label)| label)
            .collect()
    }

    /// JSON [{type, setting (the setting that shows it), time, accuracy (0..1), frac (along `duration`), text}].
    pub fn markers(&self, duration: f64) -> String {
        let markers = self
            .0
            .markers
            .iter()
            .map(|m| {
                Json::Obj(vec![
                    ("type".into(), Json::str(m.kind.name())),
                    ("setting".into(), Json::Str(m.kind.setting())),
                    ("time".into(), Json::Num(m.time)),
                    ("accuracy".into(), Json::Num(m.accuracy)),
                    ("frac".into(), Json::Num(m.fraction(duration))),
                    ("text".into(), Json::Str(m.text())),
                ])
            })
            .collect();
        Json::Arr(markers).stringify()
    }

    /// The first note after `t` (index into the notes' pairs).
    pub fn next_note(&self, t: f64) -> Option<u32> {
        self.0.next_note(t).map(|i| i as u32)
    }
}

#[wasm_bindgen(getter_with_clone)]
pub struct HoverTexts {
    pub time: String,
    pub beat: Option<String>,
    pub note_beat: Option<String>,
    pub note_accuracy: Option<String>,
}

/// The timeline's hover label at `seconds`: `beats` adds the milliseconds; `cursor_beat`: the spectrogram's beat under
/// the cursor; the next note's accuracy (%) and its beat (with beats shown).
#[wasm_bindgen]
pub fn timeline_hover(
    seconds: f64,
    beats: bool,
    cursor_beat: Option<f64>,
    note_accuracy: Option<f64>,
    note_beat: Option<f64>,
) -> HoverTexts {
    let note = note_accuracy.map(|accuracy| NextNote {
        accuracy,
        beat: note_beat,
    });
    let label = timeline::hover_label(seconds, beats, cursor_beat, note);
    HoverTexts {
        time: label.time,
        beat: label.beat,
        note_beat: label.note_beat,
        note_accuracy: label.note_accuracy,
    }
}

/// The replay speed: the base, the replay's modifier among the presets, the mistakes' slow windows.
#[wasm_bindgen]
pub struct SpeedState {
    speed: Speed,
    effective: String,
}

fn slow_mo(settings: &str) -> SlowMo {
    let values = settings_of(settings);
    SlowMo::read(|key| values.get(key).cloned())
}

#[wasm_bindgen]
impl SpeedState {
    /// Slow-mo off until [`SpeedState::set_settings`].
    #[wasm_bindgen(constructor)]
    pub fn new() -> SpeedState {
        SpeedState {
            speed: Speed::new(SlowMo::read(|_| None)),
            effective: String::new(),
        }
    }

    /// The keys of [`SpeedState::set_settings`]'s settings.
    pub fn setting_keys(&self) -> Vec<String> {
        speed::SLOW_MO_KEYS
            .iter()
            .map(|k| (*k).to_owned())
            .collect()
    }

    #[wasm_bindgen(getter)]
    pub fn base(&self) -> f64 {
        self.speed.base
    }

    /// The bar's effective speed in a mistake's window ("0.2x"), else "".
    #[wasm_bindgen(getter)]
    pub fn effective(&self) -> String {
        self.effective.clone()
    }

    /// The base (`speed` as parseFloat reads it, 4 decimals); the song's speed at `now` to set.
    pub fn set(&mut self, speed: &str, now: f64) -> f64 {
        self.speed.set(js_parse_float(speed), now)
    }

    /// The wheel over a slider (0.01) or the bar's button (0.05): the speed to set.
    pub fn wheeled(&self, from: f64, up: bool, step: f64) -> f64 {
        speed::wheeled(from, up, step)
    }

    pub fn reset(&mut self) {
        self.speed.reset();
    }

    /// The replay's own speed (`speed`: its practice speed; `modifiers`: "FS,NF") to set, undefined with ?speed
    /// (`from_url`).
    pub fn replay(&mut self, speed: Option<f64>, modifiers: &str, from_url: bool) -> Option<f64> {
        self.speed.replay(speed, modifiers, from_url)
    }

    /// JSON {presets: [{label, value, modifier, title, active}], button, label, title}.
    pub fn view(&self) -> String {
        let texts = self.speed.texts();
        let presets = self
            .speed
            .presets()
            .into_iter()
            .map(|p| {
                Json::Obj(vec![
                    ("title".into(), Json::Str(p.title())),
                    ("active".into(), Json::Bool(self.speed.is_preset(p.value))),
                    ("label".into(), Json::Str(p.label)),
                    ("value".into(), Json::Num(p.value)),
                    ("modifier".into(), Json::Bool(p.modifier)),
                ])
            })
            .collect();
        Json::Obj(vec![
            ("presets".into(), Json::Arr(presets)),
            ("button".into(), Json::Str(texts.button)),
            ("label".into(), Json::Str(texts.label)),
            ("title".into(), Json::Str(texts.title)),
        ])
        .stringify()
    }

    /// The Slow-mo on mistakes settings (JSON of [`SpeedState::setting_keys`]'s) changed; the windows follow at the next
    /// [`SpeedState::set_markers`].
    pub fn set_settings(&mut self, settings: &str) {
        self.speed.set_slow_mo(slow_mo(settings));
    }

    /// The timeline's markers as the slow windows.
    pub fn set_markers(&mut self, data: &TimelineGraphData) {
        self.speed.set_markers(Some(&data.0.markers));
    }

    /// No timeline: no slow windows.
    pub fn clear_markers(&mut self) {
        self.speed.set_markers(None);
    }

    /// The song's speed at `now`.
    pub fn effective_speed(&self, now: f64) -> f64 {
        self.speed.effective_speed(now)
    }

    /// A frame (`t`: its time, `now`: the song's): the song's new speed when it changed.
    pub fn update(&mut self, t: f64, now: f64) -> Option<f64> {
        let update = self.speed.update(t, now);
        self.effective = update.effective;
        update.set_speed
    }
}

/// The recorded practice speed, else the SS / FS / SF modifier's, else 1.
#[wasm_bindgen]
pub fn replay_speed(speed: Option<f64>, modifiers: &str) -> f64 {
    speed::replay_speed(speed, modifiers).0
}

/// Skip intro / outro.
#[wasm_bindgen]
#[derive(Default)]
pub struct IntroSkipState(IntroSkip);

#[wasm_bindgen]
impl IntroSkipState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> IntroSkipState {
        IntroSkipState::default()
    }

    /// The button: "intro", "outro" or "".
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> String {
        self.0.kind.map_or("", |k| k.name()).into()
    }

    pub fn reset(&mut self) {
        self.0.reset();
    }

    /// A new song length: then [`IntroSkipState::read_map`] with Player.object_span().
    pub fn wants_map(&self, duration: f64) -> bool {
        self.0.wants_map(duration)
    }

    pub fn read_map(&mut self, duration: f64, span: &[f32]) {
        self.0.read_map(duration, span);
    }

    /// A frame: the auto skip's seek; `now_ms`: Date.now().
    pub fn tick(
        &mut self,
        t: f64,
        playing: bool,
        auto_intro: bool,
        auto_outro: bool,
        now_ms: f64,
    ) -> Option<f64> {
        self.0.tick(SkipFrame {
            t,
            playing,
            auto_intro,
            auto_outro,
            now_ms,
        })
    }

    /// The I key's notice while the button shows.
    pub fn notice(&self) -> Option<HotkeyNotice> {
        self.0.kind.map(|k| k.notice().into())
    }

    /// The skip's seek.
    pub fn skip(&mut self, now_ms: f64) -> Option<f64> {
        self.0.skip(now_ms)
    }
}

#[wasm_bindgen]
pub enum PlaybackEnd {
    Loop,
    Finish,
}

/// At the song's end or the recorded fail time (> 0) while playing: loop or finish.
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

/// The random score's URL for the randomScoreSource setting; `fallback`: everyone's (a failing source's).
#[wasm_bindgen]
pub fn random_score_url(api_url: &str, setting: Option<String>, fallback: bool) -> String {
    let source = if fallback {
        ending::EVERYONE
    } else {
        ending::random_source(setting.as_deref())
    };
    ending::random_score_url(api_url, source)
}

/// Whether the random replay's countdown runs.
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

/// The API's random score (its JSON text); undefined without a song or a player.
#[wasm_bindgen]
pub fn random_score(json: &str) -> Option<RandomScoreInfo> {
    ending::RandomScore::parse(json).map(|s| RandomScoreInfo {
        id: s.id,
        cover: s.cover,
        song: s.song,
        player: s.player,
    })
}

/// The random replay's 10 s countdown, ticked once a second.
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

    /// "Next in 9 sec...", as the last tick left it.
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

    /// A second passed: true when the score plays now.
    pub fn tick(&mut self) -> bool {
        self.0.tick()
    }
}

#[wasm_bindgen(getter_with_clone)]
pub struct HotkeyNotice {
    pub text: String,
    pub icon: String,
}

impl From<Notice> for HotkeyNotice {
    fn from(notice: Notice) -> HotkeyNotice {
        HotkeyNotice {
            text: notice.text.into(),
            icon: notice.icon.into(),
        }
    }
}

impl From<(String, &'static str)> for HotkeyNotice {
    fn from((text, icon): (String, &'static str)) -> HotkeyNotice {
        HotkeyNotice {
            text,
            icon: icon.into(),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum HotkeyKind {
    TogglePlay,
    Fullscreen,
    Seek,
    Beat,
    Speed,
    SlowMo,
    Loop,
    Volume,
    Mute,
    Controls,
    SkipIntro,
}

/// A key's action: `forward` (Seek, Beat) or up (Speed, Volume), `fine` (Shift).
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub struct HotkeyAction {
    pub kind: HotkeyKind,
    pub forward: bool,
    pub fine: bool,
    /// Only with a replay or a map loaded.
    pub needs_load: bool,
}

/// `key`: Space, K, F, L, J, ArrowRight, ArrowLeft, Period, Comma, Minus, Equal, U, O, ArrowUp, ArrowDown, M, H, I;
/// `shortcut`: Ctrl.
#[wasm_bindgen]
pub fn hotkey(key: &str, shift: bool, shortcut: bool) -> Option<HotkeyAction> {
    let key: Key = key.parse().ok()?;
    let action = Hotkey::of(key, shift, shortcut)?;
    let (kind, forward, fine) = match action {
        Hotkey::TogglePlay => (HotkeyKind::TogglePlay, false, false),
        Hotkey::Fullscreen => (HotkeyKind::Fullscreen, false, false),
        Hotkey::Seek { forward, fine } => (HotkeyKind::Seek, forward, fine),
        Hotkey::Beat { forward, fine } => (HotkeyKind::Beat, forward, fine),
        Hotkey::Speed { up, fine } => (HotkeyKind::Speed, up, fine),
        Hotkey::SlowMo => (HotkeyKind::SlowMo, false, false),
        Hotkey::Loop => (HotkeyKind::Loop, false, false),
        Hotkey::Volume { up, fine } => (HotkeyKind::Volume, up, fine),
        Hotkey::Mute => (HotkeyKind::Mute, false, false),
        Hotkey::Controls => (HotkeyKind::Controls, false, false),
        Hotkey::SkipIntro => (HotkeyKind::SkipIntro, false, false),
    };
    Some(HotkeyAction {
        kind,
        forward,
        fine,
        needs_load: action.needs_load(),
    })
}

/// The arrow keys' seconds: `seconds` (skipSeconds / skipSecondsShift) times the base speed, at least 0.01.
#[wasm_bindgen]
pub fn hotkey_seek_step(base_speed: f64, seconds: f64) -> f64 {
    hotkeys::seek_step(base_speed, seconds)
}

/// A beat step's beats and its notice.
#[wasm_bindgen]
pub fn hotkey_beat_step(forward: bool, fine: bool) -> f64 {
    hotkeys::beat_step(forward, fine)
}

#[wasm_bindgen]
pub fn hotkey_beat_notice(forward: bool, fine: bool) -> HotkeyNotice {
    hotkeys::beat_notice(forward, fine).into()
}

/// The - / + keys' speed.
#[wasm_bindgen]
pub fn hotkey_speed(base: f64, up: bool, fine: bool) -> f64 {
    speed::stepped(base, up, fine)
}

#[wasm_bindgen]
pub fn hotkey_speed_notice(speed: f64) -> HotkeyNotice {
    hotkeys::speed_notice(speed).into()
}

#[wasm_bindgen]
pub fn hotkey_fullscreen_notice(in_fullscreen: bool) -> HotkeyNotice {
    hotkeys::fullscreen_notice(in_fullscreen).into()
}

#[wasm_bindgen]
pub fn hotkey_slow_mo_notice(on: bool) -> HotkeyNotice {
    hotkeys::slow_mo_notice(on).into()
}

#[wasm_bindgen]
pub fn hotkey_loop_notice(on: bool) -> HotkeyNotice {
    hotkeys::loop_notice(on).into()
}

#[wasm_bindgen]
pub fn hotkey_volume_notice(volume: f64, up: bool) -> HotkeyNotice {
    hotkeys::volume_notice(volume, up).into()
}

#[wasm_bindgen]
pub fn hotkey_mute_notice(muted: bool) -> HotkeyNotice {
    hotkeys::mute_notice(muted).into()
}

#[wasm_bindgen]
pub fn hotkey_controls_notice(hidden: bool) -> HotkeyNotice {
    hotkeys::controls_notice(hidden).into()
}
