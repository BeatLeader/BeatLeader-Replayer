//! The page's clock against a fake `<audio>` element and AudioContext on a manual clock (tools/song-clock-tests.mjs's
//! cases): the element's events follow Chrome's and Firefox's recorded order, the commands run as song.ts runs them.
//! Each case starts the song at T and reads the clock every frame.

use bsr_shell_play::songclock::{
    Browser, Command, Element, Observed, PageCommand, Quirks, SongClock, Voice,
};

const FRAME_MS: f64 = 1000.0 / 60.0;
const RATE: f64 = 48000.0;
const DURATION: f64 = 148.0;

#[derive(Clone, Copy, PartialEq)]
enum Flavor {
    Chrome,
    Firefox,
}

#[derive(Clone, Copy, Debug)]
enum Task {
    Meta,
    /// Chrome: the seek's events.
    SeekEvents,
    /// Firefox: the seek's first step.
    SeekBegin(u32),
    SeekEnd(u32, f64),
    /// play() on an element with data: 'playing' and the request.
    Playing(u32),
    ReadyState(u8),
}

/// The element as tools/song-clock-tests.mjs's fake (positions advance with the manual clock while it plays).
struct Fake {
    flavor: Flavor,
    preloaded: bool,
    seek_ms: f64,
    paused: bool,
    ended: bool,
    ready: u8,
    seeking: bool,
    duration: f64,
    pos: f64,
    default_start: f64,
    seek_target: f64,
    seek_id: u32,
    rate: f64,
    played: bool,
    last: f64,
    /// Case 3: the element reports this position until this time.
    far: Option<(f64, f64)>,
}

/// One case: the clock, the fakes and song.ts's glue state.
struct Run {
    now: f64,
    seq: u64,
    tasks: Vec<(f64, u64, Task)>,
    ctx_time: f64,
    ctx_at: f64,
    /// The context time read at the last observe (song.ts reads it once per call).
    ctx_read: f64,
    running: bool,
    el: Fake,
    clock: SongClock,
    media_source: bool,
    loaded: bool,
    next_request: u32,
    play_request: Option<u32>,
    metadata_loading: bool,
    waiters: Vec<u32>,
    deferred_pauses: Vec<u32>,
    recoveries: u32,
    read_in_seek: bool,
}

impl Run {
    fn new(flavor: Flavor, seek_ms: f64) -> Run {
        let browser = match flavor {
            Flavor::Chrome => Browser::Other,
            Flavor::Firefox => Browser::Firefox,
        };
        let now = 1000.0;
        let mut run = Run {
            now,
            seq: 0,
            tasks: Vec::new(),
            ctx_time: 0.0,
            ctx_at: now,
            ctx_read: 0.0,
            running: true,
            el: Fake {
                flavor,
                preloaded: true,
                seek_ms,
                paused: true,
                ended: false,
                ready: 0,
                seeking: false,
                duration: f64::NAN,
                pos: 0.0,
                default_start: 0.0,
                seek_target: 0.0,
                seek_id: 0,
                rate: 1.0,
                played: false,
                last: now,
                far: None,
            },
            clock: SongClock::for_page(Quirks::of(browser), now / 1000.0),
            media_source: false,
            loaded: false,
            next_request: 0,
            play_request: None,
            metadata_loading: false,
            waiters: Vec::new(),
            deferred_pauses: Vec::new(),
            recoveries: 0,
            read_in_seek: false,
        };
        run.observe();
        run.clock.release(false, now / 1000.0);
        run.run_commands();
        run.load_resource();
        run
    }

    fn later(&mut self, ms: f64, task: Task) {
        self.seq += 1;
        self.tasks.push((self.now + ms, self.seq, task));
    }

    fn ctx(&mut self) -> f64 {
        if self.running {
            self.ctx_time += (self.now - self.ctx_at) / 1000.0;
        }
        self.ctx_at = self.now;
        // render quanta of 128 frames
        (self.ctx_time * RATE / 128.0).floor() * 128.0 / RATE
    }

    fn advance_element(&mut self) {
        let el = &mut self.el;
        let dt = (self.now - el.last) / 1000.0;
        el.last = self.now;
        if !el.paused && !el.seeking && !el.ended && el.ready >= 3 {
            el.pos += dt * el.rate;
            el.played = true;
            if el.pos >= el.duration {
                el.pos = el.duration;
                el.ended = true;
                el.paused = true;
            }
        }
    }

    fn element_time(&mut self) -> f64 {
        self.advance_element();
        let el = &self.el;
        if let Some((position, until)) = el.far {
            if self.now < until {
                return position;
            }
        }
        if el.ready == 0 {
            el.default_start
        } else if el.seeking {
            el.seek_target
        } else {
            el.pos
        }
    }

    fn set_element_time(&mut self, t: f64) {
        self.advance_element();
        if self.el.ready == 0 {
            self.el.default_start = t;
            return;
        }
        self.seek_to(t);
    }

    fn seek_to(&mut self, t: f64) {
        self.el.seek_id += 1;
        let id = self.el.seek_id;
        self.el.seeking = true;
        self.el.seek_target = t;
        self.el.ended = false;
        if self.el.flavor == Flavor::Chrome {
            self.el.ready = self.el.ready.min(1);
            self.later(0.0, Task::SeekEvents);
        } else {
            self.later(1.0, Task::SeekBegin(id));
        }
        self.later(self.el.seek_ms, Task::SeekEnd(id, t));
    }

    fn load_resource(&mut self) {
        self.el.ready = 0;
        self.later(40.0, Task::Meta);
    }

    fn reload(&mut self) {
        self.advance_element();
        self.el.pos = 0.0;
        self.el.seeking = false;
        self.el.paused = true;
        self.el.ended = false;
        self.el.played = false;
        self.load_resource();
    }

    /// song.ts's playMediaSession.
    fn play(&mut self) {
        if self.metadata_loading {
            return;
        }
        self.advance_element();
        if self.el.ended {
            self.el.ended = false;
            self.seek_to(0.0);
        }
        self.el.paused = false;
        self.el.last = self.now;
        self.next_request += 1;
        let request = self.next_request;
        self.play_request = Some(request);
        self.metadata_loading = true;
        if self.el.ready >= 3 && !self.el.seeking {
            self.later(0.0, Task::Playing(request));
        } else {
            self.waiters.push(request);
        }
    }

    /// song.ts's pauseAudio.
    fn pause(&mut self) {
        if let Some(request) = self.play_request {
            self.deferred_pauses.push(request);
        } else {
            self.pause_element();
        }
    }

    fn pause_element(&mut self) {
        self.advance_element();
        self.el.paused = true;
    }

    fn resolved(&mut self, request: u32) {
        if self.deferred_pauses.contains(&request) {
            self.deferred_pauses.retain(|r| *r != request);
            if !self.clock.playing {
                self.pause_element();
            }
        }
        if self.play_request == Some(request) {
            self.play_request = None;
            self.metadata_loading = false;
            self.clock.hold_media_sync(self.now / 1000.0);
        }
    }

    fn fire_playing(&mut self) {
        for request in std::mem::take(&mut self.waiters) {
            self.resolved(request);
        }
    }

    fn observe(&mut self) {
        self.ctx_read = self.ctx();
        let time = self.element_time();
        let duration = if self.loaded {
            self.el.duration
        } else {
            DURATION
        };
        self.clock.observe(Observed {
            now: self.now / 1000.0,
            context_running: self.running,
            media_ready: self.loaded,
            copy_only: false,
            copy_renews: false,
            duration,
            element: Element {
                paused: self.el.paused,
                ended: self.el.ended,
                seeking: self.el.seeking,
                future_data: self.el.ready >= 3,
                time,
            },
        });
    }

    fn run_commands(&mut self) {
        for command in self.clock.take_commands() {
            match command {
                Command::Start {
                    voice: Voice::Stretched,
                    ..
                } => self.media_source = true,
                Command::Start { .. } => panic!("the copy never decodes here"),
                Command::Stop => self.media_source = false,
                Command::Rate(_) => {}
                Command::Suspend => {
                    self.ctx();
                    self.running = false;
                }
                Command::Resume => {
                    self.ctx();
                    self.running = true;
                }
                Command::Page(command) => match command {
                    PageCommand::Seek(t) => {
                        if self.read_in_seek {
                            self.current_time();
                        }
                        if self.media_source && self.el.played {
                            self.play_request = None;
                            self.metadata_loading = false;
                            self.reload();
                        }
                        self.set_element_time(t);
                    }
                    PageCommand::SetTime(t) => self.set_element_time(t),
                    PageCommand::Rate(rate) => self.el.rate = rate,
                    PageCommand::Play => self.play(),
                    PageCommand::PlayIfPaused => {
                        if self.el.paused {
                            self.play();
                        }
                    }
                    PageCommand::Pause => self.pause(),
                    PageCommand::Recovered { .. } => self.recoveries += 1,
                    PageCommand::Renew { .. } => panic!("no buffer voice here"),
                    // the copy never decodes; no capture here
                    PageCommand::AwaitCopy
                    | PageCommand::Check { .. }
                    | PageCommand::Session { .. }
                    | PageCommand::Want(_) => {}
                },
            }
        }
    }

    fn call(&mut self, call: impl FnOnce(&mut SongClock, f64, f64)) {
        self.observe();
        let (ctx, now) = (self.ctx_read, self.now / 1000.0);
        call(&mut self.clock, ctx, now);
        self.run_commands();
    }

    fn current_time(&mut self) -> f64 {
        self.observe();
        let (ctx, now) = (self.ctx_read, self.now / 1000.0);
        let t = self.clock.current_time(ctx, now);
        self.run_commands();
        t
    }

    fn task(&mut self, task: Task) {
        match task {
            Task::Meta => {
                self.el.duration = DURATION;
                self.el.ready = if self.el.preloaded { 4 } else { 1 };
                self.el.last = self.now;
                self.loaded = true;
                if self.el.default_start != 0.0 {
                    let t = self.el.default_start;
                    self.el.default_start = 0.0;
                    self.seek_to(t);
                }
            }
            // 'seeking' and 'waiting': nothing listens
            Task::SeekEvents => {}
            Task::SeekBegin(id) => {
                if id == self.el.seek_id {
                    self.el.ready = self.el.ready.min(1);
                }
            }
            Task::SeekEnd(id, t) => {
                if id != self.el.seek_id {
                    return;
                }
                self.el.pos = t;
                self.el.last = self.now;
                self.el.seeking = false;
                self.el.ready = 4;
                let seeking = self.el.seeking;
                self.clock.media_seeked(seeking);
                if !self.el.paused {
                    self.fire_playing();
                }
            }
            Task::Playing(request) => {
                self.fire_playing();
                self.resolved(request);
            }
            Task::ReadyState(ready) => self.el.ready = ready,
        }
    }

    /// Tasks and frames up to `ms` from now; each frame runs the due steps, reads the clock and the element.
    fn advance(&mut self, ms: f64, mut frame: Option<&mut dyn FnMut(&mut Run)>) {
        let end = self.now + ms;
        let mut next_frame = self.now + FRAME_MS;
        loop {
            self.tasks
                .sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let task = self.tasks.first().filter(|t| t.0 <= end).copied();
            let frame_at = if frame.is_some() && next_frame <= end {
                next_frame
            } else {
                f64::INFINITY
            };
            match task {
                Some((at, _, task)) if at <= frame_at => {
                    self.tasks.remove(0);
                    self.now = self.now.max(at);
                    self.task(task);
                }
                _ if frame_at.is_finite() => {
                    self.now = frame_at;
                    next_frame += FRAME_MS;
                    if let Some(frame) = frame.as_deref_mut() {
                        frame(self);
                    }
                }
                _ => break,
            }
        }
        self.now = end;
    }
}

type Step = (f64, fn(&mut Run));

struct Reads {
    /// [ms after the start, clock, element]
    reads: Vec<(f64, f64, f64)>,
    run: Run,
}

fn run_case(
    flavor: Flavor,
    seek_ms: f64,
    start: f64,
    ms: f64,
    steps: &[Step],
    read_in_seek: bool,
) -> Reads {
    let mut run = Run::new(flavor, seek_ms);
    run.advance(200.0, None);
    assert!(run.loaded, "the song did not load");
    run.read_in_seek = read_in_seek;
    let t0 = run.now;
    run.call(|clock, ctx, now| clock.start(start, ctx, now));
    run.read_in_seek = false;
    let mut pending: Vec<Step> = steps.to_vec();
    pending.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut reads = Vec::new();
    let mut frame = |run: &mut Run| {
        while pending.first().is_some_and(|step| step.0 <= run.now - t0) {
            (pending.remove(0).1)(run);
        }
        let t = run.current_time();
        let element = run.element_time();
        reads.push(((run.now - t0).round(), t, element));
    };
    run.advance(ms, Some(&mut frame));
    Reads { reads, run }
}

/// The worst error of the reads against T + the time since the start: a read may lag by up to `hold` ms (the start's
/// hold) but never lead.
fn clock_error(reads: &[(f64, f64, f64)], start: f64, hold: f64) -> (f64, f64) {
    let (mut worst, mut at) = (0.0f64, 0.0);
    for &(ms, t, _) in reads {
        let e = ms / 1000.0;
        let err = if t > start + e {
            t - (start + e)
        } else if t < start + e - hold / 1000.0 {
            t - (start + e - hold / 1000.0)
        } else {
            0.0
        };
        if err.abs() > worst.abs() {
            (worst, at) = (err, ms);
        }
    }
    (worst, at)
}

const FLAVORS: [Flavor; 2] = [Flavor::Chrome, Flavor::Firefox];

fn name(flavor: Flavor) -> &'static str {
    match flavor {
        Flavor::Chrome => "chrome",
        Flavor::Firefox => "firefox",
    }
}

#[test]
fn a_start_holds_while_the_element_seeks_then_runs_with_it() {
    for flavor in FLAVORS {
        for read_in_seek in [false, true] {
            let seek_ms = if read_in_seek { 8.0 } else { 50.0 };
            let r = run_case(flavor, seek_ms, 41.0, 6000.0, &[], read_in_seek);
            let (worst, at) = clock_error(&r.reads, 41.0, 300.0);
            assert!(
                worst.abs() < 0.03,
                "{}: worst {worst} at {at} ms",
                name(flavor)
            );
            let last = r.reads.last().unwrap();
            assert!((last.1 - last.2).abs() < 0.03, "{}: {last:?}", name(flavor));
            assert_eq!(r.run.recoveries, 0);
        }
    }
}

#[test]
fn a_far_position_while_held_does_not_move_the_clock() {
    for flavor in FLAVORS {
        let steps: [Step; 1] = [(3000.0, |run| {
            run.el.far = Some((142.26, run.now + 50.0));
            run.el.ready = 2;
            run.later(50.0, Task::ReadyState(4));
        })];
        let r = run_case(flavor, 50.0, 10.0, 6000.0, &steps, false);
        let (worst, at) = clock_error(&r.reads, 10.0, 300.0);
        assert!(
            worst.abs() < 0.4,
            "{}: worst {worst} at {at} ms",
            name(flavor)
        );
        let last = r.reads.last().unwrap();
        assert!((last.1 - last.2).abs() < 0.05, "{}: {last:?}", name(flavor));
        assert!(
            (last.1 - (10.0 + last.0 / 1000.0)).abs() < 0.4,
            "{}: {last:?}",
            name(flavor)
        );
    }
}

#[test]
fn an_element_moved_far_while_playing_is_sent_back() {
    for flavor in FLAVORS {
        let steps: [Step; 1] = [(3000.0, |run| {
            run.advance_element();
            run.el.pos = 142.26;
        })];
        let r = run_case(flavor, 50.0, 10.0, 8000.0, &steps, false);
        let (worst, at) = clock_error(&r.reads, 10.0, 300.0);
        assert!(
            worst.abs() < 0.4,
            "{}: worst {worst} at {at} ms",
            name(flavor)
        );
        let last = r.reads.last().unwrap();
        assert!((last.1 - last.2).abs() < 0.05, "{}: {last:?}", name(flavor));
        assert!(r.run.recoveries > 0, "{}", name(flavor));
    }
}

#[test]
fn a_stall_holds_the_clock_where_the_element_waits() {
    for flavor in FLAVORS {
        let steps: [Step; 1] = [(2000.0, |run| {
            run.el.ready = 2;
            run.later(500.0, Task::ReadyState(4));
        })];
        let r = run_case(flavor, 50.0, 30.0, 6000.0, &steps, false);
        let end = r.reads.last().unwrap();
        // the element starts a seek's 50 ms after the start, then stalls 0.5 s
        assert!((end.1 - end.2).abs() < 0.03, "{}: {end:?}", name(flavor));
        assert!(
            (end.1 - (30.0 + end.0 / 1000.0 - 0.55)).abs() < 0.03,
            "{}: {end:?}",
            name(flavor)
        );
        for &(ms, t, element) in &r.reads {
            if ms > 2050.0 && ms < 2480.0 {
                assert!(
                    (t - element).abs() < 0.02,
                    "{}: {ms} {t} {element}",
                    name(flavor)
                );
            }
        }
        assert_eq!(r.run.recoveries, 0);
    }
}

#[test]
fn a_seek_while_playing_holds_at_its_target_then_runs() {
    for flavor in FLAVORS {
        let steps: [Step; 1] = [(2000.0, |run| {
            run.call(|clock, ctx, now| clock.seek(90.0, ctx, now))
        })];
        let r = run_case(flavor, 50.0, 30.0, 6000.0, &steps, false);
        for &(ms, t, _) in r.reads.iter().filter(|read| read.0 > 2000.0) {
            assert!(
                t >= 90.0 - 0.001 && t <= 90.0 + (ms - 2000.0) / 1000.0 + 0.02,
                "{}: {ms} {t}",
                name(flavor)
            );
        }
        let end = r.reads.last().unwrap();
        assert!(
            (end.1 - end.2).abs() < 0.03 && end.1 > 93.5,
            "{}: {end:?}",
            name(flavor)
        );
        assert_eq!(r.run.recoveries, 0);
    }
}

#[test]
fn pause_holds_the_clock_and_resume_runs_it_on() {
    for flavor in FLAVORS {
        let steps: [Step; 2] = [
            (2000.0, |run| {
                run.call(|clock, ctx, now| clock.pause(ctx, now))
            }),
            (3000.0, |run| {
                run.call(|clock, ctx, now| clock.resume(ctx, now))
            }),
        ];
        let r = run_case(flavor, 50.0, 30.0, 6000.0, &steps, false);
        let paused: Vec<_> = r
            .reads
            .iter()
            .filter(|read| read.0 > 2000.0 && read.0 < 3000.0)
            .collect();
        assert!(
            paused
                .iter()
                .all(|read| (read.1 - paused[0].1).abs() < 0.001),
            "{}",
            name(flavor)
        );
        let end = r.reads.last().unwrap();
        assert!(
            (end.1 - (30.0 + end.0 / 1000.0 - 1.0)).abs() < 0.06,
            "{}: {end:?}",
            name(flavor)
        );
        assert!((end.1 - end.2).abs() < 0.06, "{}: {end:?}", name(flavor));
        assert_eq!(r.run.recoveries, 0);
    }
}

#[test]
fn a_speed_change_runs_the_clock_at_the_speed() {
    for flavor in FLAVORS {
        let steps: [Step; 1] = [(2000.0, |run| {
            run.call(|clock, ctx, now| clock.set_speed(1.5, ctx, now))
        })];
        let r = run_case(flavor, 50.0, 30.0, 6000.0, &steps, false);
        let end = r.reads.last().unwrap();
        assert!(
            (end.1 - (32.0 + (end.0 - 2000.0) / 1000.0 * 1.5)).abs() < 0.06,
            "{}: {end:?}",
            name(flavor)
        );
        assert!((end.1 - end.2).abs() < 0.06, "{}: {end:?}", name(flavor));
        assert_eq!(r.run.recoveries, 0);
    }
}
