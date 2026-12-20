use crate::fft::{RealFft, C32};
use crate::{Band, Onset, SongAnalysis};

pub(crate) const FRAME_RATE: f64 = 200.0;
// Frame i is centred at i·hop + LATENCY: the 46 ms window's flux peaks before the attack it reports.
pub(crate) const LATENCY: f64 = -0.004;
const BAND_SPLITS_HZ: [f64; 2] = [180.0, 4500.0];
const LOG_SCALE: f32 = 1000.0;

struct Filter {
    start: usize,
    weights: Vec<f32>,
    band: usize,
}

fn filterbank(n_fft: usize, sr: f64) -> Vec<Filter> {
    let bin_hz = sr / n_fft as f64;
    let top = (sr * 0.5 * 0.95).min(16000.0);
    let mut bins: Vec<usize> = Vec::new();
    let mut k = 0;
    loop {
        let f = 27.5 * 2f64.powf(k as f64 / 12.0);
        if f > top {
            break;
        }
        let b = (f / bin_hz).round() as usize;
        if b >= 1 && bins.last() != Some(&b) {
            bins.push(b);
        }
        k += 1;
    }
    if bins.first() == Some(&1) {
        bins.insert(0, 0);
    } else if let Some(&b) = bins.first() {
        bins.insert(0, b - 1);
    }
    let last = *bins.last().unwrap_or(&1);
    bins.push((last + 1).min(n_fft / 2));
    let mut out = Vec::new();
    for w in bins.windows(3) {
        let (lo, c, hi) = (w[0], w[1], w[2]);
        if !(lo < c && c < hi) {
            continue;
        }
        let mut weights = Vec::with_capacity(hi - lo - 1);
        for b in lo + 1..hi {
            let v = if b <= c {
                (b - lo) as f32 / (c - lo) as f32
            } else {
                (hi - b) as f32 / (hi - c) as f32
            };
            weights.push(v);
        }
        let sum: f32 = weights.iter().sum();
        weights.iter_mut().for_each(|v| *v /= sum);
        let hz = c as f64 * bin_hz;
        let band = BAND_SPLITS_HZ.iter().filter(|&&s| hz >= s).count();
        out.push(Filter {
            start: lo + 1,
            weights,
            band,
        });
    }
    out
}

fn window_len(sr: f64) -> usize {
    1usize << ((sr * 0.0464).log2().round() as u32).clamp(8, 14)
}

pub(crate) fn percentile(values: &[f32], q: f64) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v: Vec<f32> = values.to_vec();
    let k = ((v.len() - 1) as f64 * q).round() as usize;
    v.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
    v[k]
}

pub fn analyze(mono: &[f32], sample_rate: u32) -> SongAnalysis {
    let sr = sample_rate.max(1) as f64;
    let hop_samples = (sr / FRAME_RATE).round().max(1.0) as usize;
    let hop = hop_samples as f64 / sr;
    let n = window_len(sr);
    let filters = filterbank(n, sr);
    let window: Vec<f32> = (0..n)
        .map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos()) as f32)
        .collect();
    let norm = 2.0 / window.iter().sum::<f32>();
    let mut fft = RealFft::new(n);
    let mut frame = vec![0f32; n];
    let mut spec = vec![C32::default(); n / 2 + 1];
    let mut mag = vec![0f32; n / 2 + 1];
    let lag = ((n as f64 * 0.25 / hop_samples as f64).round() as usize).max(1);
    let frames = mono.len() / hop_samples + 1;
    let latency = (LATENCY * sr).round() as isize;
    let nf = filters.len();
    let mut history = vec![vec![0f32; nf]; lag + 1];
    let mut full = vec![0f32; frames];
    let mut bands = [vec![0f32; frames], vec![0f32; frames], vec![0f32; frames]];

    for i in -(lag as isize)..frames as isize {
        let center = i * hop_samples as isize + latency;
        let start = center - (n / 2) as isize;
        for (j, f) in frame.iter_mut().enumerate() {
            let s = start + j as isize;
            *f = if s >= 0 && (s as usize) < mono.len() {
                mono[s as usize] * window[j]
            } else {
                0.0
            };
        }
        fft.forward(&frame, &mut spec);
        for (m, c) in mag.iter_mut().zip(&spec) {
            *m = (c.re * c.re + c.im * c.im).sqrt() * norm;
        }
        let slot = (i + lag as isize).rem_euclid(lag as isize + 1) as usize;
        let prev_slot = (slot + 1) % (lag + 1);
        for (k, f) in filters.iter().enumerate() {
            let e: f32 = f
                .weights
                .iter()
                .zip(&mag[f.start..])
                .map(|(w, m)| w * m)
                .sum();
            history[slot][k] = (1.0 + LOG_SCALE * e).ln();
        }
        if i < 0 {
            continue;
        }
        let (cur, prev) = (&history[slot], &history[prev_slot]);
        let i = i as usize;
        for (k, f) in filters.iter().enumerate() {
            // SuperFlux (Böck & Widmer 2013): the reference frame is max-filtered across neighbouring bands
            let reference = prev[k.saturating_sub(1)]
                .max(prev[k])
                .max(prev[(k + 1).min(nf - 1)]);
            let d = cur[k] - reference;
            if d > 0.0 {
                full[i] += d;
                bands[f.band][i] += d;
            }
        }
    }

    let scale = |v: &mut Vec<f32>| {
        let p = percentile(v, 0.99).max(1e-6);
        v.iter_mut().for_each(|x| *x /= p);
    };
    scale(&mut full);
    bands.iter_mut().for_each(scale);
    let onsets = pick_onsets(&full, &bands, hop);

    let peaks_per_second = sr / hop_samples as f64;
    let peaks = mono
        .chunks(hop_samples)
        .map(|c| {
            c.iter()
                .fold([f32::MAX, f32::MIN], |[lo, hi], &s| [lo.min(s), hi.max(s)])
        })
        .collect();

    SongAnalysis {
        sample_rate,
        duration: mono.len() as f64 / sr,
        hop,
        onset_strength: full,
        band_strength: bands,
        onsets,
        peaks_per_second,
        peaks,
    }
}

pub(crate) fn parabolic(a: f32, b: f32, c: f32) -> f64 {
    let d = a - 2.0 * b + c;
    if d.abs() < 1e-12 {
        0.0
    } else {
        (0.5 * (a - c) / d).clamp(-0.5, 0.5) as f64
    }
}

fn pick_onsets(env: &[f32], bands: &[Vec<f32>; 3], hop: f64) -> Vec<Onset> {
    let fps = 1.0 / hop;
    let w_max = (0.03 * fps).round() as usize;
    let pre_avg = (0.10 * fps).round() as usize;
    let post_avg = (0.05 * fps).round() as usize;
    let min_gap = (0.03 * fps).round() as usize;
    let mut prefix = vec![0f64; env.len() + 1];
    for (i, v) in env.iter().enumerate() {
        prefix[i + 1] = prefix[i] + *v as f64;
    }
    let mut out: Vec<Onset> = Vec::new();
    let mut last: Option<usize> = None;
    for i in 1..env.len().saturating_sub(1) {
        let v = env[i];
        if v < 0.05 {
            continue;
        }
        let lo = i.saturating_sub(w_max);
        let hi = (i + w_max + 1).min(env.len());
        if env[lo..hi].iter().any(|&x| x > v) || env[lo..i].iter().any(|&x| x >= v) {
            continue;
        }
        let a0 = i.saturating_sub(pre_avg);
        let a1 = (i + post_avg + 1).min(env.len());
        let mean = (prefix[a1] - prefix[a0]) / (a1 - a0) as f64;
        if (v as f64) < mean + 0.07 {
            continue;
        }
        if let Some(l) = last {
            if i - l < min_gap {
                continue;
            }
        }
        last = Some(i);
        let band = (0..3)
            .max_by(|&a, &b| bands[a][i].total_cmp(&bands[b][i]))
            .unwrap_or(1);
        out.push(Onset {
            time: (i as f64 + parabolic(env[i - 1], v, env[i + 1])) * hop,
            strength: v.min(1.0),
            band: [Band::Low, Band::Mid, Band::High][band],
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth;

    #[test]
    fn filterbank_covers_bands() {
        let f = filterbank(2048, 44100.0);
        assert!(f.len() > 60);
        for b in 0..3 {
            assert!(f.iter().any(|x| x.band == b));
        }
    }

    #[test]
    fn clicks_become_onsets() {
        let sr = 44100;
        let times: Vec<f64> = (0..40).map(|i| 1.0 + i as f64 * 0.5).collect();
        let audio = synth::clicks(&times, 22.0, sr);
        let a = analyze(&audio, sr);
        assert!((a.hop - 0.005).abs() < 1e-4);
        let hop = (a.hop * sr as f64).round() as usize;
        assert_eq!(a.peaks.len(), audio.len().div_ceil(hop));
        let strong: Vec<&Onset> = a.onsets.iter().filter(|o| o.strength > 0.3).collect();
        assert_eq!(strong.len(), times.len());
        for (o, t) in strong.iter().zip(&times) {
            assert!((o.time - t).abs() < 0.03, "{} vs {}", o.time, t);
        }
    }
}
