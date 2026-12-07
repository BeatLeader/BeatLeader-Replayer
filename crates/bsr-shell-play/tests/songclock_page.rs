//! The page's clock read frame by frame with its element on a line: the checks that locate the element's sound,
//! Safari's seek lag, Firefox's suspended context at speed 0, the copy below the threshold.

use bsr_shell_play::songclock::{
    Browser, Command, Element, Measured, Observed, PageCommand, Quirks, SongClock, Voice,
};

const RATE: f64 = 48000.0;

/// A clock on the page with its element playing the song from `start` (ctx 1, now 100), no seek held.
fn playing_page(browser: Browser, start: f64) -> SongClock {
    let mut clock = SongClock::for_page(Quirks::of(browser), 100.0);
    clock.observe(observed(100.0, start));
    clock.start(start, 1.0, 100.0);
    clock.media_seeked(false);
    clock.take_commands();
    clock
}

fn observed(now: f64, element_time: f64) -> Observed {
    Observed {
        now,
        context_running: true,
        media_ready: true,
        duration: 200.0,
        element: Element {
            future_data: true,
            time: element_time,
            ..Element::default()
        },
        ..Observed::default()
    }
}

/// Reads every 1/60 s at `from` s and on for `frames` frames, the element exactly on the line through `(dt, song)`;
/// returns the last read and whether a check was asked for.
fn read_frames(clock: &mut SongClock, line: (f64, f64), from: f64, frames: u32) -> (f64, bool) {
    let mut t = 0.0;
    let mut checked = false;
    for i in 0..frames {
        let dt = from + f64::from(i) / 60.0;
        clock.observe(observed(100.0 + dt, line.1 + dt - line.0));
        t = clock.current_time(1.0 + dt, 100.0 + dt);
        checked |= clock
            .take_commands()
            .iter()
            .any(|c| matches!(c, Command::Page(PageCommand::Check { .. })));
    }
    (t, checked)
}

#[test]
fn an_early_check_corrects_the_song_time_slewed_in() {
    let mut clock = playing_page(Browser::Other, 10.0);
    // a song's first check comes once the element settled (its next is not due yet): not early
    let (_, checked) = read_frames(&mut clock, (0.0, 10.0), 0.0, 20);
    assert!(checked);
    assert_eq!(clock.check_window(None, RATE), None);
    clock.check_finished(true, 100.32);
    // the check 0.4 s after a seek is
    clock.observe(observed(100.5, 10.5));
    clock.seek(20.0, 1.5, 100.5);
    clock.take_commands();
    clock.media_seeked(false);
    let (before, checked) = read_frames(&mut clock, (0.5, 20.0), 0.5, 30);
    assert!(checked);
    assert!((before - (20.0 + 29.0 / 60.0)).abs() < 1e-9, "{before}");
    // the capture began at context time 1.95 (song time 20.45); the element really plays 20 ms ahead there
    let (from, length) = clock.check_window(Some(1.95), RATE).unwrap();
    assert!((from - (20.45 - 0.5) * RATE).abs() <= 1.0, "{from}");
    assert_eq!(length, 8192.0 + RATE);
    clock.check_located(Some(((20.45 + 0.02) * RATE - from, 0.97)));
    clock.check_finished(true, 100.99);
    let records: Vec<_> = clock.checks().copied().collect();
    assert!(!records[0].early && !records[0].used, "{records:?}");
    assert!(records[1].early && records[1].used, "{records:?}");
    let Measured::Located { song, real, .. } = records[1].measured else {
        panic!("{records:?}");
    };
    assert!(
        (song - 20.45).abs() < 1e-9 && (real - 20.47).abs() < 1e-9,
        "{song} {real}"
    );
    // corrected at a quarter of the song's progress: 20 ms in 5 frames
    let (after, _) = read_frames(&mut clock, (0.5, 20.0), 1.0, 10);
    let line = 20.0 + 0.5 + 9.0 / 60.0;
    assert!((after - (line + 0.02)).abs() < 1e-6, "{after} {line}");
}

#[test]
fn checks_learn_the_lead_as_a_median() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    // the element really plays 40 ms, then 100 ms ahead of its currentTime
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    let (from, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some(((10.4 + 0.04) * RATE - from, 0.9)));
    clock.check_finished(true, 100.49);
    let (_, checked) = read_frames(&mut clock, line, 0.5, 120);
    assert!(checked, "MEDIA_CHECK_INTERVAL later");
    let (from, _) = clock.check_window(Some(3.4), RATE).unwrap();
    clock.check_located(Some(((12.4 + 0.1) * RATE - from, 0.9)));
    clock.check_finished(true, 102.49);
    let (_, checked) = read_frames(&mut clock, line, 2.5, 120);
    assert!(checked);
    clock.check_window(Some(5.4), RATE).unwrap();
    clock.check_located(None);
    clock.check_finished(true, 104.49);
    let records: Vec<_> = clock.checks().copied().collect();
    assert_eq!(records.len(), 3);
    assert!(records.iter().all(|r| !r.early), "{records:?}");
    assert!(records[0].used && records[1].used && !records[2].used);
    // the lead before each: 0, the median of [0, 0.04], the median of [0, 0.04, 0.1]
    assert_eq!(records[0].lead, 0.0);
    assert!((records[1].lead - 0.04).abs() < 1e-9, "{records:?}");
    assert!((records[2].lead - 0.04).abs() < 1e-9, "{records:?}");
}

#[test]
fn a_check_of_an_earlier_start_does_not_count() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let (_, checked) = read_frames(&mut clock, (0.0, 10.0), 0.0, 30);
    assert!(checked);
    let (from, _) = clock.check_window(Some(1.45), RATE).unwrap();
    clock.observe(observed(100.5, 10.5));
    clock.seek(20.0, 1.5, 100.5);
    clock.check_located(Some(((10.45 + 0.02) * RATE - from, 0.97)));
    clock.check_finished(true, 100.6);
    let record = *clock.checks().last().unwrap();
    assert!(matches!(record.measured, Measured::Located { .. }) && !record.used);
    // nor one of another element
    let (_, checked) = read_frames(&mut clock, (0.5, 20.0), 0.5, 30);
    assert!(checked);
    let (from, _) = clock.check_window(Some(1.95), RATE).unwrap();
    clock.check_located(Some(((20.45 + 0.02) * RATE - from, 0.97)));
    clock.check_finished(false, 101.0);
    assert!(!clock.checks().last().unwrap().used);
}

#[test]
fn safari_holds_a_seek_until_its_seeked_at_the_target_minus_the_lag() {
    let mut clock = SongClock::for_page(Quirks::of(Browser::Safari), 100.0);
    clock.observe(observed(100.0, 0.0));
    clock.start(20.0, 1.0, 100.0);
    clock.take_commands();
    for i in 1..10 {
        let dt = f64::from(i) / 60.0;
        // the element already reports the target: not landed before its 'seeked'
        clock.observe(observed(100.0 + dt, 20.0 + dt));
        assert_eq!(clock.current_time(1.0 + dt, 100.0 + dt), 20.0 - 0.25);
        assert_eq!(clock.context_time_at(21.0), None);
    }
    // landed: on from where it held
    clock.media_seeked(false);
    clock.observe(observed(100.2, 20.2));
    let t = clock.current_time(1.2, 100.2);
    assert!(
        (t - (19.75 + (1.2 - (1.0 + 9.0 / 60.0)))).abs() < 1e-9,
        "{t}"
    );
    clock.observe(observed(100.3, 20.3));
    let t = clock.current_time(1.3, 100.3);
    assert!(
        (t - (19.75 + (1.3 - (1.0 + 9.0 / 60.0)))).abs() < 1e-9,
        "{t}"
    );
    let at = clock.context_time_at(21.0).unwrap();
    assert!((at - (1.3 + (21.0 - t))).abs() < 1e-9, "{at}");
}

#[test]
fn firefox_suspends_the_context_at_speed_zero() {
    let mut clock = playing_page(Browser::Firefox, 10.0);
    clock.observe(observed(100.1, 10.1));
    clock.set_speed(0.0, 1.1, 100.1);
    assert!(clock.take_commands().contains(&Command::Suspend));
    // suspended by the speed: a resume of the page leaves the context as it is
    clock.resume_context();
    assert!(!clock.take_commands().contains(&Command::Resume));
    clock.observe(observed(100.2, 10.1));
    clock.set_speed(1.0, 1.1, 100.2);
    assert!(clock.take_commands().contains(&Command::Resume));
}

#[test]
fn safari_plays_other_speeds_from_the_copy() {
    let mut clock = playing_page(Browser::Safari, 10.0);
    assert!(!clock.wants_buffer_source());
    clock.copy_ready = true;
    clock.observe(observed(100.1, 10.1));
    clock.set_speed(1.5, 1.1, 100.1);
    assert_eq!(clock.voice(), Some(Voice::Resampled));
    // back at 1x the copy plays on until the next start
    clock.observe(observed(100.2, 10.25));
    clock.set_speed(1.0, 1.2, 100.2);
    assert_eq!(clock.voice(), Some(Voice::Resampled));
    assert_eq!(clock.copy_limit(true), 600.0);
    assert_eq!(clock.copy_limit(false), 1800.0);
    let mut chrome = playing_page(Browser::Other, 10.0);
    assert_eq!(chrome.copy_limit(true), 1800.0);
    chrome.observe(observed(100.1, 10.1));
    chrome.set_speed(1.5, 1.1, 100.1);
    assert_eq!(chrome.voice(), Some(Voice::Stretched));
}

#[test]
fn the_copy_awaited_below_the_threshold_takes_over_once_decoded() {
    let mut clock = playing_page(Browser::Other, 10.0);
    clock.observe(observed(100.1, 10.1));
    clock.set_speed(0.05, 1.1, 100.1);
    let commands = clock.take_commands();
    assert!(
        commands.contains(&Command::Page(PageCommand::AwaitCopy)),
        "{commands:?}"
    );
    assert_eq!(clock.voice(), Some(Voice::Stretched));
    // asked once until it settles
    clock.observe(observed(100.2, 10.1));
    clock.set_speed(0.06, 1.2, 100.2);
    assert!(!clock
        .take_commands()
        .contains(&Command::Page(PageCommand::AwaitCopy)));
    clock.copy_ready = true;
    clock.observe(observed(100.3, 10.1));
    clock.copy_settled(1.3, 100.3);
    assert_eq!(clock.voice(), Some(Voice::Resampled));
}
