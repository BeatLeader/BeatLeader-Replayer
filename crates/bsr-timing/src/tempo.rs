use crate::fft::{autocorr, RealFft};
use crate::SongAnalysis;

pub(crate) const MIN_BPM: f64 = 40.0;
pub(crate) const MAX_BPM: f64 = 480.0;
// Log-normal prior over the BPM mappers choose (ranked maps: median 180, quartiles 150 / 220).
const PRIOR_CENTER: f64 = 190.0;
const PRIOR_SIGMA_OCT: f64 = 0.8;
// A beat level is supported by the half tempo (bars, backbeat) and by the double tempo (subdivisions).
const HALF_WEIGHT: f64 = 0.5;
const DOUBLE_WEIGHT: f64 = 0.5;

pub(crate) fn novelty(analysis: &SongAnalysis) -> Vec<f32> {
    let low = &analysis.band_strength[0];
    analysis
        .onset_strength
        .iter()
        .zip(low)
        .map(|(f, l)| f + 0.5 * l)
        .collect()
}

pub(crate) fn highpass(x: &[f32], radius: usize) -> Vec<f32> {
    let mut prefix = vec![0f64; x.len() + 1];
    for (i, v) in x.iter().enumerate() {
        prefix[i + 1] = prefix[i] + *v as f64;
    }
    (0..x.len())
        .map(|i| {
            let lo = i.saturating_sub(radius);
            let hi = (i + radius + 1).min(x.len());
            x[i] - ((prefix[hi] - prefix[lo]) / (hi - lo) as f64) as f32
        })
        .collect()
}

pub(crate) fn prior(bpm: f64) -> f64 {
    let z = (bpm / PRIOR_CENTER).log2() / PRIOR_SIGMA_OCT;
    (-0.5 * z * z).exp()
}

pub(crate) struct Tempogram {
    pub fps: f64,
    pub hop: usize,
    pub min_lag: usize,
    pub max_lag: usize,
    // per window: ACF / ACF(0) for lags min_lag..=max_lag, corrected for the analysis window's own taper
    pub rows: Vec<Vec<f32>>,
    pub energy: Vec<f32>,
}

impl Tempogram {
    pub fn new(envelope: &[f32], fps: f64, win_s: f64, hop_s: f64) -> Tempogram {
        let win = (win_s * fps).round() as usize;
        let hop = ((hop_s * fps).round() as usize).max(1);
        let min_lag = (60.0 * fps / MAX_BPM).floor() as usize;
        let max_lag = ((60.0 * fps / MIN_BPM).ceil() as usize).min(win / 2);
        let n = (win + max_lag + 1).next_power_of_two();
        let mut fft = RealFft::new(n);
        let taper: Vec<f32> = (0..win)
            .map(|i| {
                (0.5 - 0.5 * (2.0 * std::f64::consts::PI * (i as f64 + 0.5) / win as f64).cos())
                    as f32
            })
            .collect();
        let mut taper_acf = Vec::new();
        autocorr(&mut fft, &taper, max_lag, &mut taper_acf);
        let hp = highpass(envelope, (0.5 * fps) as usize);
        let mut rows = Vec::new();
        let mut energy = Vec::new();
        let mut buf = vec![0f32; win];
        let mut acf = Vec::new();
        let mut start = 0isize - (win / 2) as isize;
        while start + (win as isize) / 2 < envelope.len() as isize || rows.is_empty() {
            for (j, b) in buf.iter_mut().enumerate() {
                let s = start + j as isize;
                *b = if s >= 0 && (s as usize) < hp.len() {
                    hp[s as usize] * taper[j]
                } else {
                    0.0
                };
            }
            autocorr(&mut fft, &buf, max_lag, &mut acf);
            let e = acf[0].max(1e-9);
            rows.push(
                (min_lag..=max_lag)
                    .map(|l| acf[l] / e * taper_acf[0] / taper_acf[l].max(1e-9))
                    .collect(),
            );
            energy.push(acf[0]);
            start += hop as isize;
        }
        Tempogram {
            fps,
            hop,
            min_lag,
            max_lag,
            rows,
            energy,
        }
    }

    pub fn lag(&self, bpm: f64) -> f64 {
        60.0 * self.fps / bpm
    }

    pub fn sample(row: &[f32], min_lag: usize, lag: f64) -> f32 {
        let x = lag - min_lag as f64;
        if x < 0.0 || x > (row.len() - 1) as f64 {
            return 0.0;
        }
        let i = x.floor() as usize;
        let f = (x - i as f64) as f32;
        let j = (i + 1).min(row.len() - 1);
        row[i] * (1.0 - f) + row[j] * f
    }

    pub fn global(&self) -> Vec<f32> {
        let len = self.max_lag - self.min_lag + 1;
        let mut g = vec![0f32; len];
        let total: f32 = self.energy.iter().sum::<f32>().max(1e-9);
        for (row, e) in self.rows.iter().zip(&self.energy) {
            for (gi, v) in g.iter_mut().zip(row) {
                *gi += v * e / total;
            }
        }
        g
    }
}

pub(crate) struct TempoChoice {
    pub bpm: f64,
    // ×2, ×½, ×3/2, ×2/3 of `bpm` as (bpm, score share), best first
    pub alternatives: Vec<(f64, f32)>,
    pub share: f32,
}

fn salience_near(global: &[f32], min_lag: usize, fps: f64, bpm: f64, tol: f64) -> f64 {
    let lo = 60.0 * fps / (bpm * (1.0 + tol));
    let hi = 60.0 * fps / (bpm * (1.0 - tol));
    let mut best = Tempogram::sample(global, min_lag, 60.0 * fps / bpm) as f64;
    let mut l = lo.ceil();
    while l <= hi {
        best = best.max(Tempogram::sample(global, min_lag, l) as f64);
        l += 1.0;
    }
    best
}

fn metrical_score(global: &[f32], min_lag: usize, fps: f64, bpm: f64) -> f64 {
    let s1 = salience_near(global, min_lag, fps, bpm, 0.01).max(0.0);
    let s2 = salience_near(global, min_lag, fps, bpm * 0.5, 0.01).max(0.0);
    let s3 = salience_near(global, min_lag, fps, bpm * 2.0, 0.01).max(0.0);
    (s1 + HALF_WEIGHT * s2 + DOUBLE_WEIGHT * s3) * prior(bpm)
}

pub(crate) fn choose(tempogram: &Tempogram) -> TempoChoice {
    let global = tempogram.global();
    let fps = tempogram.fps;
    let mut best = (120.0, 0.0);
    for i in 1..global.len() - 1 {
        if global[i] > global[i - 1] && global[i] >= global[i + 1] && global[i] > 0.0 {
            let lag = (tempogram.min_lag + i) as f64
                + crate::onset::parabolic(global[i - 1], global[i], global[i + 1]);
            let bpm = 60.0 * fps / lag;
            if !(MIN_BPM..=MAX_BPM).contains(&bpm) {
                continue;
            }
            let score = metrical_score(&global, tempogram.min_lag, fps, bpm);
            if score > best.1 {
                best = (bpm, score);
            }
        }
    }
    let mut alternatives: Vec<(f64, f32)> = [2.0, 0.5, 1.5, 2.0 / 3.0]
        .iter()
        .map(|r| best.0 * r)
        .filter(|b| (MIN_BPM..=MAX_BPM).contains(b))
        .map(|b| (b, metrical_score(&global, tempogram.min_lag, fps, b) as f32))
        .collect();
    let total = best.1 as f32 + alternatives.iter().map(|a| a.1).sum::<f32>();
    let share = if total > 0.0 {
        best.1 as f32 / total
    } else {
        0.0
    };
    for a in alternatives.iter_mut() {
        a.1 = if total > 0.0 { a.1 / total } else { 0.0 };
    }
    alternatives.sort_by(|a, b| b.1.total_cmp(&a.1));
    TempoChoice {
        bpm: best.0,
        alternatives,
        share,
    }
}

// Viterbi path over a log-spaced tempo grid around `center` (one state per tempogram row): tempo steps cost a fixed
// jump penalty, so only sustained evidence moves the path.
pub(crate) fn tempo_path(tempogram: &Tempogram, center: f64) -> Vec<f64> {
    const STEP: f64 = 0.01;
    const SPAN: i32 = 38;
    const JUMP: f64 = 2.0;
    const PULL: f64 = 1.5;
    let states: Vec<f64> = (-SPAN..=SPAN)
        .map(|s| center * (1.0 + STEP).powi(s))
        .collect();
    let ns = states.len();
    let pull: Vec<f64> = states
        .iter()
        .map(|b| -PULL * (b / center).log2().powi(2))
        .collect();
    let emit = |row: &[f32], s: usize| -> f64 {
        let v = Tempogram::sample(row, tempogram.min_lag, tempogram.lag(states[s])).max(0.0) as f64;
        (v + 0.05).ln() + pull[s]
    };
    let rows = tempogram.rows.len();
    let mut score: Vec<f64> = (0..ns).map(|s| emit(&tempogram.rows[0], s)).collect();
    let mut back = vec![vec![0u16; ns]; rows];
    let mut next = vec![0f64; ns];
    for r in 1..rows {
        // best predecessor: a neighbour (free) or anywhere (jump)
        let (jbest, jarg) =
            score.iter().enumerate().fold(
                (f64::MIN, 0),
                |acc, (i, &v)| if v > acc.0 { (v, i) } else { acc },
            );
        for s in 0..ns {
            let mut best = (jbest - JUMP, jarg);
            for (p, &v) in score
                .iter()
                .enumerate()
                .take(s + 2)
                .skip(s.saturating_sub(1))
            {
                if v > best.0 {
                    best = (v, p);
                }
            }
            next[s] = best.0 + emit(&tempogram.rows[r], s);
            back[r][s] = best.1 as u16;
        }
        std::mem::swap(&mut score, &mut next);
    }
    let mut s = (0..ns)
        .max_by(|&a, &b| score[a].total_cmp(&score[b]))
        .unwrap_or(0);
    let mut path = vec![0f64; rows];
    for r in (0..rows).rev() {
        path[r] = states[s];
        s = back[r][s] as usize;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pulse(bpm: f64, secs: f64, fps: f64) -> Vec<f32> {
        let n = (secs * fps) as usize;
        let p = 60.0 * fps / bpm;
        (0..n)
            .map(|i| {
                let ph = (i as f64 / p).fract();
                let d = ph.min(1.0 - ph) * p;
                (-(d * d) / 2.0).exp() as f32
            })
            .collect()
    }

    #[test]
    fn tempogram_finds_pulse() {
        let envelope = pulse(150.0, 60.0, 200.0);
        let tempogram = Tempogram::new(&envelope, 200.0, 6.0, 0.5);
        let c = choose(&tempogram);
        assert!((c.bpm - 150.0).abs() < 1.0, "{}", c.bpm);
    }

    #[test]
    fn path_follows_tempo_step() {
        let mut envelope = pulse(120.0, 40.0, 200.0);
        envelope.extend(pulse(132.0, 40.0, 200.0));
        let tempogram = Tempogram::new(&envelope, 200.0, 6.0, 0.5);
        let path = tempo_path(&tempogram, 126.0);
        let at = |t: f64| path[(t / 0.5) as usize];
        assert!((at(15.0) - 120.0).abs() < 2.0, "{}", at(15.0));
        assert!((at(65.0) - 132.0).abs() < 2.0, "{}", at(65.0));
    }
}
