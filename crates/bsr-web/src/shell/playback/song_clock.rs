//! The page calls `observe` before each other call, then runs what `take_commands` returns: 4 floats per command.

use bsr_shell_core::json::Json;
use bsr_shell_play::songclock::{
    self, Browser, CheckFailure, Command, Element, Measured, Observed, PageCommand, Quirks, Voice,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum SongBrowser {
    Other = 0,
    Firefox = 1,
    Safari = 2,
}

/// A command of [`SongClock::take_commands`], then 3 values (0 when unused).
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum SongCommand {
    /// A copy voice: when, offset, rate.
    StartCopy = 0,
    StartMedia = 1,
    Stop = 2,
    Rate = 3,
    Suspend = 4,
    Resume = 5,
    /// A new AudioBufferSourceNode takes over the copy: when, offset, rate.
    Renew = 6,
    /// The element seeks (song.ts may reload it first): time.
    Seek = 7,
    /// The element's currentTime: time.
    SetTime = 8,
    MediaRate = 9,
    Play = 10,
    PlayIfPaused = 11,
    Pause = 12,
    /// The element was far from the song: its position, the song's.
    Recovered = 13,
    AwaitCopy = 14,
    /// A capture of this many samples of the element: check_window.
    Check = 15,
    Session = 16,
    Want = 17,
}

#[wasm_bindgen(js_name = SongClock)]
pub struct WebSongClock {
    clock: songclock::SongClock,
    ctx: f64,
    now: f64,
}

#[wasm_bindgen(js_class = SongClock)]
impl WebSongClock {
    #[wasm_bindgen(constructor)]
    pub fn new(browser: SongBrowser, now: f64) -> WebSongClock {
        let browser = match browser {
            SongBrowser::Other => Browser::Other,
            SongBrowser::Firefox => Browser::Firefox,
            SongBrowser::Safari => Browser::Safari,
        };
        WebSongClock {
            clock: songclock::SongClock::for_page(Quirks::of(browser), now),
            ctx: 0.0,
            now,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn observe(
        &mut self,
        ctx: f64,
        now: f64,
        context_running: bool,
        media_ready: bool,
        copy_only: bool,
        copy_renews: bool,
        duration: f64,
        paused: bool,
        ended: bool,
        seeking: bool,
        future_data: bool,
        element_time: f64,
        stalled_at: Option<f64>,
        resumed_position: Option<f64>,
        resumed_time: f64,
    ) {
        self.ctx = ctx;
        self.now = now;
        self.clock.observe(Observed {
            now,
            context_running,
            media_ready,
            copy_only,
            copy_renews,
            duration,
            element: Element {
                paused,
                ended,
                seeking,
                future_data,
                time: element_time,
            },
        });
        self.clock
            .set_stall(stalled_at, resumed_position.map(|p| (p, resumed_time)));
    }

    /// The song time now, without the sound delay.
    pub fn current_time(&mut self) -> f64 {
        self.clock.current_time(self.ctx, self.now)
    }

    pub fn start(&mut self, time: f64) {
        self.clock.start(time, self.ctx, self.now);
    }

    pub fn pause(&mut self) {
        self.clock.pause(self.ctx, self.now);
    }

    pub fn resume(&mut self) {
        self.clock.resume(self.ctx, self.now);
    }

    pub fn seek(&mut self, time: f64) {
        self.clock.seek(time, self.ctx, self.now);
    }

    pub fn set_speed(&mut self, rate: f64) {
        self.clock.set_speed(rate, self.ctx, self.now);
    }

    pub fn set_pitch_compensation(&mut self, enabled: bool, threshold: f64) {
        self.clock
            .set_pitch_compensation(enabled, threshold, self.ctx, self.now);
    }

    pub fn release(&mut self, silent: bool) {
        self.clock.release(silent, self.now);
    }

    pub fn resume_context(&mut self) {
        self.clock.resume_context();
    }

    pub fn unlock(&mut self) {
        self.clock.unlock();
    }

    pub fn context_time_at(&self, time: f64) -> Option<f64> {
        self.clock.context_time_at(time)
    }

    pub fn play_point(&mut self) -> f64 {
        self.clock.play_point(self.ctx, self.now)
    }

    pub fn copy_settled(&mut self) {
        self.clock.copy_settled(self.ctx, self.now);
    }

    pub fn media_seeked(&mut self, seeking: bool) {
        self.clock.media_seeked(seeking);
    }

    pub fn hold_media_sync(&mut self, now: f64) {
        self.clock.hold_media_sync(now);
    }

    pub fn check_window(&mut self, capture: Option<f64>, sample_rate: f64) -> Option<Vec<f64>> {
        self.clock
            .check_window(capture, sample_rate)
            .map(|(from, length)| vec![from, length])
    }

    pub fn check_located(&mut self, lag: Option<f64>, matched: f64) {
        self.clock.check_located(lag.map(|lag| (lag, matched)));
    }

    pub fn check_finished(&mut self, same_element: bool, now: f64) {
        self.clock.check_finished(same_element, now);
    }

    pub fn check_dropped(&mut self) {
        self.clock.check_dropped();
    }

    pub fn checks(&self) -> String {
        let num = |value: f64| {
            if value.is_finite() {
                Json::Num(value)
            } else {
                Json::Null
            }
        };
        let records = self.clock.checks().map(|record| {
            let mut fields = vec![
                ("at".to_owned(), num(record.at_ms)),
                ("early".to_owned(), Json::Bool(record.early)),
                ("used".to_owned(), Json::Bool(record.used)),
            ];
            match record.measured {
                Measured::Failed { reason, song } => {
                    let reason = match reason {
                        CheckFailure::Capture => "capture",
                        CheckFailure::Clock => "clock",
                        CheckFailure::Reference => "reference",
                    };
                    fields.push(("failed".to_owned(), Json::str(reason)));
                    if let Some(song) = song {
                        fields.push(("song".to_owned(), num(song)));
                    }
                }
                Measured::Located {
                    song,
                    real,
                    element,
                    matched,
                } => fields.extend([
                    ("song".to_owned(), num(song)),
                    ("real".to_owned(), num(real)),
                    ("element".to_owned(), num(element)),
                    ("match".to_owned(), num(matched)),
                ]),
            }
            fields.push(("lead".to_owned(), num(record.lead)));
            Json::Obj(fields)
        });
        Json::Arr(records.collect()).stringify()
    }

    #[wasm_bindgen(getter)]
    pub fn speed(&self) -> f64 {
        self.clock.speed
    }

    #[wasm_bindgen(getter)]
    pub fn playing(&self) -> bool {
        self.clock.playing
    }

    #[wasm_bindgen(getter)]
    pub fn copy_ready(&self) -> bool {
        self.clock.copy_ready
    }

    #[wasm_bindgen(setter)]
    pub fn set_copy_ready(&mut self, ready: bool) {
        self.clock.copy_ready = ready;
    }

    #[wasm_bindgen(getter)]
    pub fn element_rate(&self) -> f64 {
        self.clock.element_rate()
    }

    #[wasm_bindgen(getter)]
    pub fn media_first(&self) -> bool {
        self.clock.media_first()
    }

    pub fn copy_limit(&self, beside_element: bool) -> f64 {
        self.clock.copy_limit(beside_element)
    }

    pub fn has_commands(&self) -> bool {
        self.clock.has_commands()
    }

    pub fn take_commands(&mut self) -> Vec<f64> {
        let commands = self.clock.take_commands();
        let mut out = Vec::with_capacity(commands.len() * 4);
        for command in commands {
            let (kind, values) = encode(command);
            out.push(kind as u32 as f64);
            out.extend(values);
        }
        out
    }
}

fn encode(command: Command) -> (SongCommand, [f64; 3]) {
    match command {
        Command::Start {
            voice: Voice::Resampled,
            when,
            offset,
            rate,
        } => (SongCommand::StartCopy, [when, offset, rate]),
        Command::Start {
            voice: Voice::Stretched,
            when,
            offset,
            rate,
        } => (SongCommand::StartMedia, [when, offset, rate]),
        Command::Stop => (SongCommand::Stop, [0.0; 3]),
        Command::Rate(rate) => (SongCommand::Rate, [rate, 0.0, 0.0]),
        Command::Suspend => (SongCommand::Suspend, [0.0; 3]),
        Command::Resume => (SongCommand::Resume, [0.0; 3]),
        Command::Page(command) => match command {
            PageCommand::Renew { when, offset, rate } => (SongCommand::Renew, [when, offset, rate]),
            PageCommand::Seek(time) => (SongCommand::Seek, [time, 0.0, 0.0]),
            PageCommand::SetTime(time) => (SongCommand::SetTime, [time, 0.0, 0.0]),
            PageCommand::Rate(rate) => (SongCommand::MediaRate, [rate, 0.0, 0.0]),
            PageCommand::Play => (SongCommand::Play, [0.0; 3]),
            PageCommand::PlayIfPaused => (SongCommand::PlayIfPaused, [0.0; 3]),
            PageCommand::Pause => (SongCommand::Pause, [0.0; 3]),
            PageCommand::Recovered { position, expected } => {
                (SongCommand::Recovered, [position, expected, 0.0])
            }
            PageCommand::AwaitCopy => (SongCommand::AwaitCopy, [0.0; 3]),
            PageCommand::Check { length } => (SongCommand::Check, [f64::from(length), 0.0, 0.0]),
            PageCommand::Session { position } => (SongCommand::Session, [position, 0.0, 0.0]),
            PageCommand::Want(time) => (SongCommand::Want, [time, 0.0, 0.0]),
        },
    }
}
