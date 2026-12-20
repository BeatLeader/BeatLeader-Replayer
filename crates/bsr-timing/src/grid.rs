use std::ops::Range;

use crate::onset::{parabolic, percentile};
use crate::tempo::{self, Tempogram};
use crate::{beats, sections, SongAnalysis, TempoRegion, TimingGuess};

// 8 s windows (4 s apart) whose own beat phase strays this far from the one-BPM grid, or that no longer resemble the
// song's beat pattern at that BPM, are "bad"; a run of DRIFT_RUN bad windows or DRIFT_SHARE of them makes the song
// a candidate for tempo sections. Pattern changes alone (breakdowns, intros) shift single windows by up to ~20 ms.
const STEADY_TOL: f64 = 0.025;
const MIN_PATTERN_CORR: f32 = 0.3;
const DRIFT_RUN: usize = 3;
const DRIFT_SHARE: f64 = 0.2;
// A rounder BPM replaces the fitted one when its fold sharpness is at least (1 - ROUND_EPS) of the best.
const ROUND_EPS: f64 = 0.05;
// Bar position reported only when its beat class beats the runner-up by this (relative).
const DOWNBEAT_MARGIN: f32 = 0.2;

// x >= 0; `f64::fract` is a libm call on baseline x86-64 and wasm
pub(crate) fn frac(x: f64) -> f64 {
    x - (x as u64) as f64
}

// Mean envelope per beat-phase bin over the frames in `range` (bin 0 = phase 0 = song time 0).
pub(crate) fn fold(
    envelope: &[f32],
    fps: f64,
    period: f64,
    nb: usize,
    range: Range<usize>,
) -> Vec<f32> {
    let mut sum = vec![0f64; nb];
    let mut cnt = vec![0u32; nb];
    let scale = nb as f64 / (period * fps);
    for i in range {
        let b = ((i as f64 * scale) as u64 % nb as u64) as usize;
        sum[b] += envelope[i] as f64;
        cnt[b] += 1;
    }
    sum.iter()
        .zip(&cnt)
        .map(|(s, &c)| if c > 0 { (s / c as f64) as f32 } else { 0.0 })
        .collect()
}

// The envelope above its 60th percentile, as (frame, excess): the only part that can shape a fold.
pub(crate) struct Peaks {
    frames: Vec<u32>,
    values: Vec<f32>,
}

impl Peaks {
    pub fn new(envelope: &[f32]) -> Peaks {
        let floor = percentile(envelope, 0.6);
        let (mut frames, mut values) = (Vec::new(), Vec::new());
        for (i, &v) in envelope.iter().enumerate() {
            if v > floor {
                frames.push(i as u32);
                values.push(v - floor);
            }
        }
        Peaks { frames, values }
    }

    // normalised to a mean of 1 per bin
    fn fold(&self, fps: f64, period: f64, nb: usize, range: &Range<usize>) -> Vec<f32> {
        let lo = self.frames.partition_point(|&f| (f as usize) < range.start);
        let hi = self.frames.partition_point(|&f| (f as usize) < range.end);
        let mut h = vec![0f32; nb];
        let scale = nb as f64 / (period * fps);
        for (&i, &v) in self.frames[lo..hi].iter().zip(&self.values[lo..hi]) {
            h[(i as f64 * scale) as u64 as usize % nb] += v;
        }
        let total: f32 = h.iter().sum::<f32>().max(1e-9);
        h.iter_mut().for_each(|x| *x *= nb as f32 / total);
        h
    }
}

pub(crate) fn smooth_circ(h: &[f32], sigma_bins: f64) -> Vec<f32> {
    let nb = h.len() as isize;
    let sigma = sigma_bins.max(0.3);
    let r = ((3.0 * sigma).ceil() as isize).min(nb / 2);
    let k: Vec<f32> = (-r..=r)
        .map(|d| (-0.5 * (d as f64 / sigma).powi(2)).exp() as f32)
        .collect();
    let ks: f32 = k.iter().sum();
    (0..nb)
        .map(|i| {
            let mut acc = 0.0;
            for (j, w) in k.iter().enumerate() {
                acc += w * h[(i + j as isize - r).rem_euclid(nb) as usize];
            }
            acc / ks
        })
        .collect()
}

fn sharpness(h: &[f32]) -> f64 {
    let mean = h.iter().sum::<f32>() / h.len() as f32;
    let max = h.iter().cloned().fold(f32::MIN, f32::max);
    (max - mean) as f64
}

pub(crate) fn fold_score(
    peaks: &Peaks,
    fps: f64,
    bpm: f64,
    nb: usize,
    sigma_s: f64,
    range: &Range<usize>,
) -> f64 {
    let period = 60.0 / bpm;
    sharpness(&smooth_circ(
        &peaks.fold(fps, period, nb, range),
        sigma_s / period * nb as f64,
    ))
}

pub(crate) fn fine_bins(bpm: f64) -> usize {
    ((60.0 / bpm / 0.001).round() as usize).clamp(64, 1024)
}

// The BPM within `span` (relative) of `center` whose fold over `range` is sharpest: coarse (15 ms smoothing), then
// fine (3 ms). Over a whole song a 0.01 BPM error already smears the fold by several ms.
pub(crate) fn fit_bpm(
    peaks: &Peaks,
    fps: f64,
    center: f64,
    span: f64,
    range: &Range<usize>,
) -> (f64, f64) {
    let coarse_step = center * 1.2e-4;
    let steps = (span / 1.2e-4).round() as i32;
    let mut best = (center, f64::MIN);
    for k in -steps..=steps {
        let b = center + k as f64 * coarse_step;
        let s = fold_score(peaks, fps, b, 128, 0.015, range);
        if s > best.1 {
            best = (b, s);
        }
    }
    let mid = best.0;
    let fine_step = center * 1.2e-5;
    let mut best = (mid, f64::MIN);
    for k in -30..=30 {
        let b = mid + k as f64 * fine_step;
        let s = fold_score(peaks, fps, b, fine_bins(b), 0.003, range);
        if s > best.1 {
            best = (b, s);
        }
    }
    best
}

// Mappers' BPMs are nearly always whole numbers, halves a little more.
pub(crate) fn round_bpm(
    peaks: &Peaks,
    fps: f64,
    fitted: f64,
    score: f64,
    range: &Range<usize>,
) -> f64 {
    for r in [fitted.round(), (fitted * 2.0).round() / 2.0] {
        if (r - fitted).abs() < 1e-9 {
            return r;
        }
        let s = fold_score(peaks, fps, r, fine_bins(r), 0.003, range);
        if s >= (1.0 - ROUND_EPS) * score {
            return r;
        }
    }
    (fitted * 1000.0).round() / 1000.0
}

fn circular_mean_phase(beats: &[f64], weights: &[f32], period: f64) -> f64 {
    let (mut c, mut s) = (0.0, 0.0);
    for (b, w) in beats.iter().zip(weights) {
        let a = 2.0 * std::f64::consts::PI * frac(b / period);
        c += a.cos() * *w as f64;
        s += a.sin() * *w as f64;
    }
    (s.atan2(c) / (2.0 * std::f64::consts::PI)).rem_euclid(1.0)
}

// The fold peak within `radius` (cycles) of `near` (cycles), sub-bin.
pub(crate) fn fold_phase(h: &[f32], near: f64, radius: f64) -> f64 {
    let nb = h.len() as isize;
    let c = (near * nb as f64).round() as isize;
    let r = (radius * nb as f64).round() as isize;
    let at = |i: isize| h[i.rem_euclid(nb) as usize];
    let mut m = c;
    for i in c - r..=c + r {
        if at(i) > at(m) {
            m = i;
        }
    }
    ((m as f64 + parabolic(at(m - 1), at(m), at(m + 1))) / nb as f64).rem_euclid(1.0)
}

struct Drift {
    longest_run: usize,
    bad_share: f64,
}

// Each 8 s window's fold at the global period, cross-correlated with the whole song's fold: the shift is how far the
// window's beats sit from the global grid.
fn drift(envelope: &[f32], fps: f64, bpm: f64, global: &[f32]) -> Drift {
    let period = 60.0 / bpm;
    let nb = global.len();
    let g_mean = global.iter().sum::<f32>() / nb as f32;
    let g: Vec<f32> = global.iter().map(|v| v - g_mean).collect();
    let g_norm = g.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
    let win = (8.0 * fps) as usize;
    let hop = (4.0 * fps) as usize;
    let max_shift = (nb / 4) as isize;
    let mut windows = Vec::new();
    let mut start = 0;
    while start + win / 2 < envelope.len() {
        let end = (start + win).min(envelope.len());
        let l = smooth_circ(
            &fold(envelope, fps, period, nb, start..end),
            0.005 / period * nb as f64,
        );
        let l_mean = l.iter().sum::<f32>() / nb as f32;
        let l: Vec<f32> = l.iter().map(|v| v - l_mean).collect();
        let l_norm = l.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        let corr = |s: isize| -> f32 {
            let mut acc = 0.0;
            for b in 0..nb {
                acc += l[b] * g[(b as isize + s).rem_euclid(nb as isize) as usize];
            }
            acc / (l_norm * g_norm)
        };
        let mut best = (0isize, f32::MIN);
        for s in -max_shift..=max_shift {
            let c = corr(s);
            if c > best.1 {
                best = (s, c);
            }
        }
        let (s, c) = best;
        let sub = parabolic(corr(s - 1), c, corr(s + 1));
        let energy = envelope[start..end].iter().sum::<f32>() / (end - start) as f32;
        windows.push(((s as f64 + sub) / nb as f64 * period, c, energy));
        start += hop;
    }
    let energies: Vec<f32> = windows.iter().map(|w| w.2).collect();
    let med = percentile(&energies, 0.5);
    let (mut bad, mut counted, mut run, mut longest_run) = (0, 0, 0, 0);
    for &(d, c, e) in &windows {
        // quiet windows (intros, breaks) neither break nor extend a run
        if e < 0.5 * med {
            continue;
        }
        counted += 1;
        if c < MIN_PATTERN_CORR || d.abs() > STEADY_TOL {
            bad += 1;
            run += 1;
            longest_run = longest_run.max(run);
        } else {
            run = 0;
        }
    }
    Drift {
        longest_run,
        bad_share: if counted > 0 {
            bad as f64 / counted as f64
        } else {
            0.0
        },
    }
}

fn downbeat(analysis: &SongAnalysis, first_beat: f64, bpm: f64) -> Option<f64> {
    let period = 60.0 / bpm;
    let fps = 1.0 / analysis.hop;
    let at = |env: &[f32], t: f64| -> f32 {
        let c = (t * fps).round() as isize;
        (c - 2..=c + 2)
            .filter(|&i| i >= 0 && (i as usize) < env.len())
            .map(|i| env[i as usize])
            .fold(0.0, f32::max)
    };
    let mut score = [0f32; 4];
    let mut count = [0u32; 4];
    let mut k = 0usize;
    loop {
        let t = first_beat + k as f64 * period;
        if t >= analysis.duration {
            break;
        }
        // kick, accent and crash weigh for a bar start, the backbeat snare against it
        let s = at(&analysis.band_strength[0], t)
            + at(&analysis.onset_strength, t)
            + at(&analysis.band_strength[2], t)
            - at(&analysis.band_strength[1], t);
        score[k % 4] += s;
        count[k % 4] += 1;
        k += 1;
    }
    let mean: Vec<f32> = (0..4).map(|i| score[i] / count[i].max(1) as f32).collect();
    let mut order: Vec<usize> = (0..4).collect();
    order.sort_by(|&x, &y| mean[y].total_cmp(&mean[x]));
    let (b, s) = (mean[order[0]], mean[order[1]]);
    (b > 0.0 && (b - s) / b > DOWNBEAT_MARGIN).then(|| first_beat + order[0] as f64 * period)
}

// Energy share of picked onsets within 10 ms of the grid's 1/4 or 1/3 points, above what random onsets would score.
fn grid_fit_quality(analysis: &SongAnalysis, guess: &TimingGuess) -> f32 {
    let (mut on, mut total) = (0f64, 0f64);
    let mut baseline = 0f64;
    for onset in &analysis.onsets {
        let beat = guess.time_to_beat(onset.time);
        let r = guess
            .regions
            .iter()
            .rev()
            .find(|r| r.start_time <= onset.time)
            .or(guess.regions.first());
        let Some(r) = r else { continue };
        let beat_len = 60.0 / r.bpm;
        let tol = 0.010 / beat_len;
        let near = [4.0, 3.0].iter().any(|d| {
            let x = beat * d;
            (x - x.round()).abs() / d <= tol
        });
        let w = onset.strength as f64;
        total += w;
        if near {
            on += w;
        }
        baseline += w * (6.0 * 2.0 * tol).min(1.0);
    }
    if total <= 0.0 {
        return 0.0;
    }
    let (q, b) = (on / total, baseline / total);
    (((q - b) / (1.0 - b).max(1e-6)).clamp(0.0, 1.0)) as f32
}

pub(crate) fn guess(analysis: &SongAnalysis) -> TimingGuess {
    let fps = 1.0 / analysis.hop.max(1e-6);
    let envelope = tempo::novelty(analysis);
    if envelope.len() < (fps * 4.0) as usize {
        return TimingGuess {
            bpm: 120.0,
            steady: true,
            regions: vec![TempoRegion {
                start_time: 0.0,
                start_beat: 0.0,
                bpm: 120.0,
            }],
            ..Default::default()
        };
    }
    let tempogram = Tempogram::new(&envelope, fps, 6.0, 0.5);
    let choice = tempo::choose(&tempogram);
    let bpm0 = choice.bpm;
    let p0 = 60.0 * fps / bpm0;
    let raw = beats::track(&envelope, |_| p0, beats::TIGHTNESS);
    let refined: Vec<f64> = beats::refine(&envelope, &raw, 4)
        .iter()
        .map(|f| f / fps)
        .collect();
    let weights: Vec<f32> = raw.iter().map(|&b| envelope[b].max(0.05)).collect();

    let peaks = Peaks::new(&envelope);
    let all = 0..envelope.len();
    let (fitted, score) = fit_bpm(&peaks, fps, bpm0, 0.02, &all);
    let bpm = round_bpm(&peaks, fps, fitted, score, &all);
    let period = 60.0 / bpm;
    let nb = fine_bins(bpm);
    let global = smooth_circ(
        &fold(&envelope, fps, period, nb, all),
        0.003 / period * nb as f64,
    );
    // the tracked beats pick which fold peak is the beat (not an off-beat)
    let near = circular_mean_phase(&refined, &weights, period);
    let first_beat = fold_phase(&global, near, 0.125) * period;

    let drift = drift(&envelope, fps, bpm, &global);
    let drifting = drift.longest_run >= DRIFT_RUN || drift.bad_share >= DRIFT_SHARE;

    let mut guess = TimingGuess {
        bpm,
        confidence: 0.0,
        alternatives: choice
            .alternatives
            .iter()
            .map(|&(b, s)| (b * bpm / bpm0, s))
            .collect(),
        first_beat,
        downbeat: None,
        beats: refined,
        steady: true,
        regions: vec![TempoRegion {
            start_time: first_beat,
            start_beat: 0.0,
            bpm,
        }],
    };

    if drifting {
        let path = tempo::tempo_path(&tempogram, bpm);
        if let Some(regions) = sections::regions(&envelope, &peaks, fps, &tempogram, &path, bpm) {
            let rows = path.len();
            let row_frames = tempogram.hop as f64;
            let period_at = |f: usize| -> f64 {
                let x = f as f64 / row_frames;
                let i = (x.floor() as usize).min(rows - 1);
                let j = (i + 1).min(rows - 1);
                let t = x - i as f64;
                60.0 * fps / (path[i] * (1.0 - t) + path[j] * t)
            };
            let raw = beats::track(&envelope, period_at, beats::TIGHTNESS);
            guess.beats = beats::refine(&envelope, &raw, 4)
                .iter()
                .map(|f| f / fps)
                .collect();
            guess.bpm = sections::dominant_bpm(&regions, analysis.duration);
            guess.first_beat = regions[0].start_time;
            guess.steady = false;
            guess.regions = regions;
        }
    }

    guess.downbeat = downbeat(analysis, guess.first_beat, guess.regions[0].bpm);
    let q = grid_fit_quality(analysis, &guess);
    // P(BPM equals the mapper's): logistic fit on the evaluation corpus
    let z = -3.85
        + 6.79 * choice.share as f64
        + 2.04 * q as f64
        + if guess.steady { 1.05 } else { 0.0 };
    guess.confidence = (1.0 / (1.0 + (-z).exp())) as f32;
    guess
}

#[cfg(test)]
mod tests {
    use crate::{analyze, synth};

    #[test]
    fn steady_click_track() {
        let sr = 44100;
        let beats = synth::steady_beats(128.0, 0.731, 200);
        let audio = synth::drum_loop(&beats, 0.5, sr);
        let g = crate::guess_timing(&analyze(&audio, sr));
        assert!(g.steady);
        assert!((g.bpm - 128.0).abs() < 0.01, "{}", g.bpm);
        let p = 60.0 / 128.0;
        let e = ((g.first_beat - 0.731) / p).rem_euclid(1.0);
        assert!(e.min(1.0 - e) * p < 0.012, "phase {}", g.first_beat);
    }

    #[test]
    fn tempo_change_regions() {
        let sr = 44100;
        let mut beats = synth::steady_beats(120.0, 0.5, 80);
        let t = *beats.last().unwrap() + 60.0 / 150.0;
        beats.extend(synth::steady_beats(150.0, t, 150));
        let audio = synth::drum_loop(&beats, 0.5, sr);
        let g = crate::guess_timing(&analyze(&audio, sr));
        assert!(!g.steady);
        assert_eq!(g.regions.len(), 2, "{:?}", g.regions);
        assert!((g.regions[0].bpm - 120.0).abs() < 0.2, "{:?}", g.regions);
        assert!((g.regions[1].bpm - 150.0).abs() < 0.2, "{:?}", g.regions);
        assert!(
            (g.regions[1].start_time - t).abs() < 0.05,
            "{:?} vs {t}",
            g.regions
        );
        assert!((g.bpm - 150.0).abs() < 0.2);
    }

    #[test]
    fn swing_keeps_the_beat() {
        let sr = 44100;
        let beats = synth::steady_beats(140.0, 1.0, 220);
        let audio = synth::drum_loop(&beats, 2.0 / 3.0, sr);
        let g = crate::guess_timing(&analyze(&audio, sr));
        assert!(
            (g.bpm - 140.0).abs() < 0.05,
            "{} {:?}",
            g.bpm,
            g.alternatives
        );
        assert!(g.steady);
    }
}
