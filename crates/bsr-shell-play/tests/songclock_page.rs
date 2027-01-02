//! The page's clock read frame by frame with its element on a line: the checks that locate the element's sound,
//! Safari's seek lag, Firefox's suspended context at speed 0, the copy below the threshold.

use bsr_shell_play::songclock::{
    Browser, CheckFailure, Command, Element, Measured, Observed, PageCommand, Quirks, SongClock,
    Voice,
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
fn an_early_check_corrects_the_song_time_at_once_and_it_stays() {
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
    let (from, length, expected) = clock.check_window(Some(1.95), RATE).unwrap();
    assert!((from - (20.45 - 1.0) * RATE).abs() <= 1.0, "{from}");
    assert_eq!(length, 8192.0 + 2.0 * RATE);
    assert!((expected - RATE).abs() <= 1.0, "{expected}");
    clock.check_located(Some(((20.45 + 0.02) * RATE - from, 0.97)));
    clock.check_finished(true, 100.99);
    let records: Vec<_> = clock.checks().copied().collect();
    assert!(!records[0].early && !records[0].used, "{records:?}");
    assert!(records[1].early && records[1].used, "{records:?}");
    assert!((records[1].step - 0.02).abs() < 1e-9, "{records:?}");
    let Measured::Located { song, real, .. } = records[1].measured else {
        panic!("{records:?}");
    };
    assert!(
        (song - 20.45).abs() < 1e-9 && (real - 20.47).abs() < 1e-9,
        "{song} {real}"
    );
    let (after, _) = read_frames(&mut clock, (0.5, 20.0), 1.0, 1);
    assert!((after - (20.5 + 0.02)).abs() < 1e-6, "{after}");
    // the windows after take the element's lead instead of moving the song back
    let (after, _) = read_frames(&mut clock, (0.5, 20.0), 1.0 + 1.0 / 60.0, 120);
    assert!((after - (22.5 + 0.02)).abs() < 1e-6, "{after}");
}

#[test]
fn later_checks_correct_the_song_time_too() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    // the element really plays 10 ms ahead of its currentTime
    let (from, _, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some(((10.4 + 0.01) * RATE - from, 0.9)));
    clock.check_finished(true, 100.49);
    let (t, _) = read_frames(&mut clock, line, 0.5, 1);
    assert!((t - 10.51).abs() < 1e-6, "{t}");
    let (_, checked) = read_frames(&mut clock, line, 0.5 + 1.0 / 60.0, 119);
    assert!(checked, "MEDIA_CHECK_INTERVAL later");
    let (from, _, _) = clock.check_window(Some(3.4), RATE).unwrap();
    clock.check_located(Some(((12.4 + 0.01) * RATE - from, 0.9)));
    clock.check_finished(true, 102.49);
    let (_, checked) = read_frames(&mut clock, line, 2.5, 120);
    assert!(checked);
    clock.check_window(Some(5.4), RATE).unwrap();
    clock.check_located(None);
    clock.check_finished(true, 104.49);
    let (t, _) = read_frames(&mut clock, line, 4.5, 1);
    assert!((t - 14.51).abs() < 1e-6, "{t}");
    let records: Vec<_> = clock.checks().copied().collect();
    assert_eq!(records.len(), 3);
    assert!(records.iter().all(|r| !r.early), "{records:?}");
    assert!(records[0].used && records[1].used && !records[2].used);
    let steps: Vec<_> = records.iter().map(|r| r.step).collect();
    assert!(
        (steps[0] - 0.01).abs() < 1e-9 && steps[1] == 0.0 && steps[2] == 0.0,
        "{steps:?}"
    );
}

#[test]
fn a_large_check_correction_waits_for_the_next_check_to_agree() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    // located a beat off: held back, the next check asked at once
    let (from, _, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some(((10.4 + 0.25) * RATE - from, 0.95)));
    clock.check_finished(true, 100.49);
    let (t, checked) = read_frames(&mut clock, line, 0.5, 10);
    assert!(checked);
    assert!((t - (10.5 + 9.0 / 60.0)).abs() < 1e-6, "{t}");
    // it finds the song where the clock has it
    let (from, _, _) = clock.check_window(Some(1.55), RATE).unwrap();
    clock.check_located(Some((10.55 * RATE - from, 0.95)));
    clock.check_finished(true, 100.7);
    let (t, _) = read_frames(&mut clock, line, 0.7, 1);
    assert!((t - 10.7).abs() < 1e-6, "{t}");
    // two that agree move it
    let (_, checked) = read_frames(&mut clock, line, 0.7 + 1.0 / 60.0, 120);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(3.55), RATE).unwrap();
    clock.check_located(Some(((12.55 + 0.25) * RATE - from, 0.95)));
    clock.check_finished(true, 102.7);
    let (_, checked) = read_frames(&mut clock, line, 2.7 + 1.0 / 60.0, 10);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(3.75), RATE).unwrap();
    clock.check_located(Some(((12.75 + 0.25) * RATE - from, 0.95)));
    clock.check_finished(true, 102.9);
    let (t, _) = read_frames(&mut clock, line, 2.9, 1);
    assert!((t - (12.9 + 0.25)).abs() < 1e-6, "{t}");
    let records: Vec<_> = clock.checks().copied().collect();
    let early: Vec<_> = records.iter().map(|r| r.early).collect();
    assert_eq!(early, [false, true, false, true], "{records:?}");
    let steps: Vec<_> = records.iter().map(|r| r.step).collect();
    assert!(
        steps[..3] == [0.0; 3] && (steps[3] - 0.25).abs() < 1e-9,
        "{steps:?}"
    );
}

#[test]
fn a_sound_more_than_half_a_second_behind_its_element_is_found_and_followed() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some(((10.4 - 0.6) * RATE - from, 0.95)));
    clock.check_finished(true, 100.49);
    let (_, checked) = read_frames(&mut clock, line, 0.5, 10);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.55), RATE).unwrap();
    clock.check_located(Some(((10.55 - 0.6) * RATE - from, 0.95)));
    clock.check_finished(true, 100.7);
    let (t, _) = read_frames(&mut clock, line, 0.7, 1);
    assert!((t - (10.7 - 0.6)).abs() < 1e-6, "{t}");
    // the element is not sent after the song, and the windows keep the song with the sound
    let mut t = 0.0;
    for i in 1..=120 {
        let dt = 0.7 + f64::from(i) / 60.0;
        clock.observe(observed(100.0 + dt, 10.0 + dt));
        t = clock.current_time(1.0 + dt, 100.0 + dt);
        let commands = clock.take_commands();
        assert!(
            !commands.iter().any(|c| matches!(
                c,
                Command::Page(PageCommand::Recovered { .. } | PageCommand::Seek(_))
            )),
            "{commands:?}"
        );
    }
    assert!((t - (12.7 - 0.6)).abs() < 1e-6, "{t}");
}

#[test]
fn a_lead_taken_after_one_start_is_not_carried_to_the_next() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some(((10.4 - 0.6) * RATE - from, 0.99)));
    clock.check_finished(true, 100.49);
    let (_, checked) = read_frames(&mut clock, line, 0.5, 10);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.55), RATE).unwrap();
    clock.check_located(Some(((10.55 - 0.6) * RATE - from, 0.99)));
    clock.check_finished(true, 100.7);
    let (_, checked) = read_frames(&mut clock, line, 0.7, 120);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(3.6), RATE).unwrap();
    clock.check_located(Some(((12.6 - 0.6) * RATE - from, 0.99)));
    clock.check_finished(true, 102.69);
    assert!((clock.checks().last().unwrap().lead + 0.6).abs() < 1e-6);
    clock.observe(observed(102.75, 12.75));
    clock.seek(50.0, 3.75, 102.75);
    clock.take_commands();
    clock.media_seeked(false);
    let (_, checked) = read_frames(&mut clock, (2.75, 50.0), 2.75, 30);
    assert!(checked);
    clock.check_window(None, RATE);
    clock.check_finished(true, 103.25);
    assert_eq!(clock.checks().last().unwrap().lead, 0.0);
}

#[test]
fn checks_that_keep_disagreeing_wait_for_the_interval() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some(((10.4 + 0.25) * RATE - from, 0.95)));
    clock.check_finished(true, 100.49);
    let (_, checked) = read_frames(&mut clock, line, 0.5, 10);
    assert!(checked, "asked at once");
    let (from, _, _) = clock.check_window(Some(1.55), RATE).unwrap();
    clock.check_located(Some(((10.55 - 0.25) * RATE - from, 0.95)));
    clock.check_finished(true, 100.7);
    let (_, checked) = read_frames(&mut clock, line, 0.7, 10);
    assert!(checked, "asked at once again");
    let (from, _, _) = clock.check_window(Some(1.75), RATE).unwrap();
    clock.check_located(Some(((10.75 + 0.1) * RATE - from, 0.95)));
    clock.check_finished(true, 100.9);
    let (t, checked) = read_frames(&mut clock, line, 0.9, 60);
    assert!(!checked, "the next one at the interval");
    assert!((t - (10.9 + 59.0 / 60.0)).abs() < 1e-6, "{t}");
    assert!(clock.checks().all(|r| r.step == 0.0));
}

#[test]
fn a_large_correction_is_confirmed_by_any_check_since_it() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some(((10.4 - 0.4) * RATE - from, 0.99)));
    clock.check_finished(true, 100.49);
    let (_, checked) = read_frames(&mut clock, line, 0.5, 10);
    assert!(checked);
    // a weaker match a little off
    let (from, _, _) = clock.check_window(Some(1.55), RATE).unwrap();
    clock.check_located(Some(((10.55 - 0.43) * RATE - from, 0.88)));
    clock.check_finished(true, 100.7);
    let (_, checked) = read_frames(&mut clock, line, 0.7, 10);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.75), RATE).unwrap();
    clock.check_located(Some(((10.75 - 0.4) * RATE - from, 0.99)));
    clock.check_finished(true, 100.9);
    let (t, _) = read_frames(&mut clock, line, 0.9, 1);
    assert!((t - (10.9 - 0.4)).abs() < 1e-6, "{t}");
    let steps: Vec<_> = clock.checks().map(|r| r.step).collect();
    assert!(
        steps[..2] == [0.0; 2] && (steps[2] + 0.4).abs() < 1e-9,
        "{steps:?}"
    );
}

#[test]
fn while_checks_locate_the_sound_an_element_that_moves_asks_for_one() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let line = (0.0, 10.0);
    let (_, checked) = read_frames(&mut clock, line, 0.0, 30);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.4), RATE).unwrap();
    clock.check_located(Some((10.4 * RATE - from, 0.95)));
    clock.check_finished(true, 100.49);
    let (t, _) = read_frames(&mut clock, line, 0.5, 30);
    assert!((t - (10.5 + 29.0 / 60.0)).abs() < 1e-6, "{t}");
    // currentTime jumps 15 ms, its sound does not: no step until a check says so
    let moved = (0.0, 10.015);
    let (t, checked) = read_frames(&mut clock, moved, 1.0, 66);
    assert!(checked, "asked before the interval");
    assert!((t - (11.0 + 65.0 / 60.0)).abs() < 1e-6, "{t}");
    let (from, _, _) = clock.check_window(Some(2.95), RATE).unwrap();
    clock.check_located(Some((11.95 * RATE - from, 0.95)));
    clock.check_finished(true, 102.15);
    let (t, checked) = read_frames(&mut clock, moved, 2.2, 120);
    assert!(checked, "the interval's");
    assert!((t - (12.2 + 119.0 / 60.0)).abs() < 1e-6, "{t}");
    assert!(clock.checks().all(|r| r.step == 0.0));
}

#[test]
fn readings_in_render_chunks_do_not_pull_the_song_back_from_the_frame_time() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let chunk = 512.0 / RATE;
    let mut last: Option<f64> = None;
    for i in 0..240 {
        let dt = f64::from(i) / 60.0;
        let reading = ((1.0 + dt) / chunk).floor() * chunk;
        clock.observe(observed(100.0 + dt, 10.0 + dt));
        let t = clock.current_time(reading, 100.0 + dt);
        clock.take_commands();
        if let Some(last) = last.filter(|_| i > 60) {
            assert!((t - last - 1.0 / 60.0).abs() < 1e-9, "{i}: {}", t - last);
        }
        last = Some(t);
    }
}

#[test]
fn a_clock_carried_ahead_of_the_context_goes_back_while_the_song_carries_on() {
    let mut clock = playing_page(Browser::Other, 10.0);
    // the context stands still for 5 frames, then runs on 5 frames behind the frame time
    let context = |i: u32| {
        let frames = if i < 60 {
            i
        } else if i < 65 {
            60
        } else {
            i - 5
        };
        1.0 + f64::from(frames) / 60.0
    };
    let mut mapped = Vec::new();
    for i in 0..240 {
        let dt = f64::from(i) / 60.0;
        clock.observe(observed(100.0 + dt, 10.0 + dt));
        let t = clock.current_time(context(i), 100.0 + dt);
        clock.take_commands();
        assert!((t - (10.0 + dt)).abs() < 1e-6, "{i}: {t}");
        mapped.push(clock.context_time_at(t).unwrap());
    }
    // ahead of every reading of a CARRY_WINDOW
    assert!(
        (mapped[119] - (1.0 + 119.0 / 60.0)).abs() < 1e-6,
        "{}",
        mapped[119]
    );
    for i in [120, 239] {
        assert!(
            (mapped[i] - context(i as u32)).abs() < 1e-6,
            "{i}: {}",
            mapped[i]
        );
    }
}

#[test]
fn a_check_while_the_clock_is_ahead_of_every_reading_does_not_count() {
    let mut clock = playing_page(Browser::Other, 10.0);
    // the context stands still for 5 frames, then runs on 5 frames behind the frame time
    let context = |i: u32| 1.0 + f64::from(if i < 5 { i } else { i.max(10) - 5 }) / 60.0;
    let mut checked = false;
    for i in 0..30 {
        let dt = f64::from(i) / 60.0;
        clock.observe(observed(100.0 + dt, 10.0 + dt));
        clock.current_time(context(i), 100.0 + dt);
        checked |= clock
            .take_commands()
            .iter()
            .any(|c| matches!(c, Command::Page(PageCommand::Check { .. })));
    }
    assert!(checked);
    assert_eq!(clock.check_window(Some(context(25)), RATE), None);
    clock.check_finished(true, 100.5);
    let record = *clock.checks().last().unwrap();
    assert!(
        matches!(
            record.measured,
            Measured::Failed {
                reason: CheckFailure::Clock,
                ..
            }
        ) && !record.used,
        "{record:?}"
    );
}

#[test]
fn an_element_that_falls_behind_moves_the_song_time_without_a_slew() {
    let mut clock = playing_page(Browser::Other, 10.0);
    read_frames(&mut clock, (0.0, 10.0), 0.0, 60);
    let mut last = None;
    let mut steps = Vec::new();
    for i in 60..180 {
        let dt = f64::from(i) / 60.0;
        clock.observe(observed(100.0 + dt, 10.0 + dt - 0.04));
        let t = clock.current_time(1.0 + dt, 100.0 + dt);
        if let Some(last) = last {
            let jump: f64 = t - last - 1.0 / 60.0;
            if jump.abs() > 1e-6 {
                steps.push(jump);
            }
        }
        last = Some(t);
    }
    assert!(steps.len() <= 2, "{steps:?}");
    assert!((steps.iter().sum::<f64>() + 0.04).abs() < 1e-3, "{steps:?}");
}

#[test]
fn a_check_of_an_earlier_start_does_not_count() {
    let mut clock = playing_page(Browser::Other, 10.0);
    let (_, checked) = read_frames(&mut clock, (0.0, 10.0), 0.0, 30);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.45), RATE).unwrap();
    clock.observe(observed(100.5, 10.5));
    clock.seek(20.0, 1.5, 100.5);
    clock.check_located(Some(((10.45 + 0.02) * RATE - from, 0.97)));
    clock.check_finished(true, 100.6);
    let record = *clock.checks().last().unwrap();
    assert!(matches!(record.measured, Measured::Located { .. }) && !record.used);
    // nor one of another element
    let (_, checked) = read_frames(&mut clock, (0.5, 20.0), 0.5, 30);
    assert!(checked);
    let (from, _, _) = clock.check_window(Some(1.95), RATE).unwrap();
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
        assert_eq!(clock.current_time(1.0 + dt, 100.0 + dt), 20.0 - 0.225);
        assert_eq!(clock.context_time_at(21.0), None);
    }
    // landed: on from where it held
    clock.media_seeked(false);
    clock.observe(observed(100.2, 20.2));
    let t = clock.current_time(1.2, 100.2);
    assert!(
        (t - (19.775 + (1.2 - (1.0 + 9.0 / 60.0)))).abs() < 1e-9,
        "{t}"
    );
    clock.observe(observed(100.3, 20.3));
    let t = clock.current_time(1.3, 100.3);
    assert!(
        (t - (19.775 + (1.3 - (1.0 + 9.0 / 60.0)))).abs() < 1e-9,
        "{t}"
    );
    let at = clock.context_time_at(21.0).unwrap();
    assert!((at - (1.3 + (21.0 - t))).abs() < 1e-9, "{at}");
}

/// Safari seeks to `target` at context time `ctx` (now 99 + ctx) and lands at once; its first check finds the sound
/// `behind` the song. Returns where the seek held the song.
fn safari_seek_checked(clock: &mut SongClock, target: f64, ctx: f64, behind: f64) -> f64 {
    clock.observe(observed(99.0 + ctx, target));
    clock.seek(target, ctx, 99.0 + ctx);
    clock.take_commands();
    let held = clock.current_time(ctx, 99.0 + ctx);
    clock.media_seeked(false);
    let (_, checked) = read_frames(clock, (ctx - 1.0, held), ctx - 1.0, 30);
    assert!(checked);
    let capture = ctx + 0.45;
    let (from, _, _) = clock.check_window(Some(capture), RATE).unwrap();
    let song = held + 0.45;
    clock.check_located(Some(((song - behind) * RATE - from, 0.99)));
    clock.check_finished(true, 99.0 + ctx + 0.49);
    let Measured::Located { song: at, .. } = clock.checks().last().unwrap().measured else {
        panic!("{:?}", clock.checks().last());
    };
    assert!((at - song).abs() < 1e-6, "{at} {song}");
    held
}

#[test]
fn one_seek_s_lag_is_learned_only_once_another_agrees() {
    let mut clock = playing_page(Browser::Safari, 10.0);
    assert_eq!(
        safari_seek_checked(&mut clock, 20.0, 2.0, 0.6),
        20.0 - 0.225
    );
    assert_eq!(
        safari_seek_checked(&mut clock, 40.0, 4.0, 0.6),
        40.0 - 0.225
    );
    let held = safari_seek_checked(&mut clock, 60.0, 6.0, 0.0);
    assert!((held - (60.0 - 0.825)).abs() < 1e-6, "{held}");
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
fn safari_plays_the_copy_once_decoded() {
    let mut clock = SongClock::for_page(Quirks::of(Browser::Safari), 100.0);
    clock.observe(observed(100.0, 10.0));
    clock.start(10.0, 1.0, 100.0);
    assert_eq!(clock.voice(), Some(Voice::Stretched));
    let commands = clock.take_commands();
    assert!(
        commands.contains(&Command::Page(PageCommand::AwaitCopy)),
        "{commands:?}"
    );
    clock.media_seeked(false);
    clock.copy_ready = true;
    clock.observe(observed(100.5, 10.5));
    clock.copy_settled(1.5, 100.5);
    assert_eq!(clock.voice(), Some(Voice::Resampled));
    let commands = clock.take_commands();
    let offset = commands
        .iter()
        .find_map(|c| match c {
            Command::Start {
                voice: Voice::Resampled,
                when,
                offset,
                rate,
            } => {
                assert!((when - 1.54).abs() < 1e-9 && *rate == 1.0, "{commands:?}");
                Some(*offset)
            }
            _ => None,
        })
        .unwrap();
    assert!((offset - 10.54).abs() < 1e-9, "{commands:?}");
    assert!(
        commands.contains(&Command::Page(PageCommand::SetTime(offset))),
        "{commands:?}"
    );
    // a seek starts the copy there: no wait for the element's 'seeked'
    clock.observe(observed(101.0, 11.0));
    clock.seek(30.0, 2.0, 101.0);
    let commands = clock.take_commands();
    assert!(
        commands.contains(&Command::Start {
            voice: Voice::Resampled,
            when: 2.04,
            offset: 30.0,
            rate: 1.0
        }) && commands.contains(&Command::Page(PageCommand::Seek(30.0))),
        "{commands:?}"
    );
    clock.observe(observed(101.1, 11.1));
    let t = clock.current_time(2.1, 101.1);
    assert!((t - 30.06).abs() < 1e-9, "{t}");
    for speed in [1.5, 1.0] {
        clock.observe(observed(101.2, 30.1));
        clock.set_speed(speed, 2.2, 101.2);
        assert_eq!(clock.voice(), Some(Voice::Resampled));
    }
    let mut long = observed(101.3, 30.2);
    long.duration = 700.0;
    clock.observe(long);
    assert!(!clock.wants_buffer_source());
    assert_eq!(clock.copy_limit(true), 600.0);
    assert_eq!(clock.copy_limit(false), 1800.0);
    let mut chrome = playing_page(Browser::Other, 10.0);
    assert_eq!(chrome.copy_limit(true), 1800.0);
    chrome.observe(observed(100.1, 10.1));
    chrome.set_speed(1.5, 1.1, 100.1);
    assert_eq!(chrome.voice(), Some(Voice::Stretched));
}

#[test]
fn a_copy_decoded_before_the_song_s_start_starts_with_the_song() {
    let mut clock = SongClock::for_page(Quirks::of(Browser::Safari), 100.0);
    clock.observe(observed(100.0, 0.0));
    clock.start(0.0, 1.0, 100.0);
    clock.media_seeked(false);
    clock.take_commands();
    // the element starting: the clock held its start lag before the song
    let mut starting = observed(100.1, 0.0);
    starting.element.future_data = false;
    clock.observe(starting);
    assert_eq!(clock.current_time(1.1, 100.1), 0.0);
    clock.copy_ready = true;
    starting.now = 100.2;
    clock.observe(starting);
    clock.copy_settled(1.2, 100.2);
    let commands = clock.take_commands();
    let Some(Command::Start {
        voice: Voice::Resampled,
        when,
        offset,
        ..
    }) = commands.iter().find(|c| matches!(c, Command::Start { .. }))
    else {
        panic!("{commands:?}");
    };
    assert!((when - 1.59).abs() < 1e-9 && *offset == 0.0, "{commands:?}");
    clock.observe(observed(100.7, 0.11));
    let t = clock.current_time(1.7, 100.7);
    assert!((t - 0.11).abs() < 1e-9, "{t}");
}

#[test]
fn a_copy_taking_over_from_a_carried_clock_starts_where_the_clock_has_it() {
    let mut clock = playing_page(Browser::Safari, 10.0);
    // the context's reading stands still for 4 frames: the clock carries on ahead of it
    let mut ctx = 1.0;
    let mut now = 100.0;
    for i in 1..=30 {
        now = 100.0 + f64::from(i) / 60.0;
        if !(10..14).contains(&i) {
            ctx += 1.0 / 60.0;
        }
        clock.observe(observed(now, 10.0 + (now - 100.0)));
        clock.current_time(ctx, now);
    }
    clock.take_commands();
    clock.copy_ready = true;
    now += 1.0 / 60.0;
    ctx += 1.0 / 60.0;
    clock.observe(observed(now, 10.0 + (now - 100.0)));
    clock.copy_settled(ctx, now);
    let commands = clock.take_commands();
    let Some(&Command::Start {
        voice: Voice::Resampled,
        when,
        offset,
        ..
    }) = commands.iter().find(|c| matches!(c, Command::Start { .. }))
    else {
        panic!("{commands:?}");
    };
    let at = clock.context_time_at(offset).unwrap();
    assert!((at - when).abs() < 1e-6, "{at} {when}");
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
