//! The map preview's song spectrogram (web/spectrum-worker.js): channel 0, halved to ~22 kHz, 40 Hz to 11 kHz log
//! rows, 60 dB under the peak. Keeps the JS's Float32Array stores (f32 values, f64 sums).

use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

pub(crate) const COLUMNS: usize = 2048;
pub(crate) const ROWS: usize = 128;
const FFT_SIZE: usize = 1024;
const FLOOR_DB: f64 = 60.0;
/// Above it the song is halved first.
const HALVE_ABOVE_RATE: f64 = 32000.0;
const LOWEST_HZ: f64 = 40.0;
const HIGHEST_HZ: f64 = 11000.0;

/// (level, RGBA) stops.
const COLOUR_RAMP: [(f64, [f64; 4]); 5] = [
    (0.0, [12.0, 11.0, 20.0, 0.0]),
    (0.3, [64.0, 34.0, 120.0, 150.0]),
    (0.55, [142.0, 84.0, 233.0, 210.0]),
    (0.8, [232.0, 49.0, 125.0, 240.0]),
    (1.0, [255.0, 214.0, 232.0, 255.0]),
];

fn colour_at(level: f64) -> [f64; 4] {
    if level <= 0.0 {
        return COLOUR_RAMP[0].1;
    }
    for i in 1..COLOUR_RAMP.len() {
        let (b, colour_b) = COLOUR_RAMP[i];
        if level <= b {
            let (a, colour_a) = COLOUR_RAMP[i - 1];
            let f = (level - a) / (b - a);
            return [0, 1, 2, 3].map(|k| colour_a[k] + (colour_b[k] - colour_a[k]) * f);
        }
    }
    COLOUR_RAMP[COLOUR_RAMP.len() - 1].1
}

/// In place, radix 2, the twiddles from the tables.
fn fft(re: &mut [f32], im: &mut [f32], cos: &[f32], sin: &[f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len >> 1;
        let step = n / len;
        for i in (0..n).step_by(len) {
            for k in 0..half {
                let (c, s) = (cos[k * step] as f64, sin[k * step] as f64);
                let (a, b) = (i + k, i + k + half);
                let tr = re[b] as f64 * c + im[b] as f64 * s;
                let ti = im[b] as f64 * c - re[b] as f64 * s;
                re[b] = (re[a] as f64 - tr) as f32;
                im[b] = (im[a] as f64 - ti) as f32;
                re[a] = (re[a] as f64 + tr) as f32;
                im[a] = (im[a] as f64 + ti) as f32;
            }
        }
        len <<= 1;
    }
}

/// RGBA, COLUMNS x ROWS, low frequencies at the bottom.
fn spectrogram(pcm: &[f32], rate: f64) -> Vec<u8> {
    let (pcm, rate): (Vec<f32>, f64) = if rate <= HALVE_ABOVE_RATE {
        (pcm.to_vec(), rate)
    } else {
        (
            (0..pcm.len() / 2)
                .map(|i| (0.5 * (pcm[2 * i] as f64 + pcm[2 * i + 1] as f64)) as f32)
                .collect(),
            rate / 2.0,
        )
    };
    let size = FFT_SIZE;
    let pi = std::f64::consts::PI;
    let cos: Vec<f32> = (0..size / 2)
        .map(|k| libm::cos((2.0 * pi * k as f64) / size as f64) as f32)
        .collect();
    let sin: Vec<f32> = (0..size / 2)
        .map(|k| libm::sin((2.0 * pi * k as f64) / size as f64) as f32)
        .collect();
    let hann: Vec<f32> = (0..size)
        .map(|i| (0.5 - 0.5 * libm::cos((2.0 * pi * i as f64) / (size - 1) as f64)) as f32)
        .collect();
    let (low, high) = (LOWEST_HZ, HIGHEST_HZ.min(rate / 2.0));
    let bin_hz = rate / size as f64;
    let row_edges: Vec<usize> = (0..=ROWS)
        .map(|r| {
            ((low * (high / low).powf(r as f64 / ROWS as f64)) / bin_hz)
                .round()
                .min((size / 2 - 1) as f64)
                .max(1.0) as usize
        })
        .collect();
    let (mut re, mut im) = (vec![0f32; size], vec![0f32; size]);
    let mut power = vec![0f32; COLUMNS * ROWS];
    let mut peak = 1e-12f64;
    let span = pcm.len() as i64;
    for c in 0..COLUMNS {
        let centre = (((c as f64 + 0.5) / COLUMNS as f64) * span as f64).round() as i64;
        let start = centre - (size / 2) as i64;
        for i in 0..size {
            let j = start + i as i64;
            re[i] = if j >= 0 && j < span {
                (pcm[j as usize] as f64 * hann[i] as f64) as f32
            } else {
                0.0
            };
            im[i] = 0.0;
        }
        fft(&mut re, &mut im, &cos, &sin);
        for r in 0..ROWS {
            let a = row_edges[r];
            let b = (a + 1).max(row_edges[r + 1]);
            let sum: f64 = (a..b)
                .map(|k| re[k] as f64 * re[k] as f64 + im[k] as f64 * im[k] as f64)
                .sum();
            let p = (sum / (b - a) as f64) as f32;
            power[c * ROWS + r] = p;
            if p as f64 > peak {
                peak = p as f64;
            }
        }
    }
    let mut rgba = vec![0u8; COLUMNS * ROWS * 4];
    let peak_db = 10.0 * peak.log10();
    for c in 0..COLUMNS {
        for r in 0..ROWS {
            let db = 10.0 * (power[c * ROWS + r] as f64 + 1e-20).log10() - peak_db;
            let level = (1.0 + db / FLOOR_DB).clamp(0.0, 1.0);
            let colour = colour_at(level);
            let o = ((ROWS - 1 - r) * COLUMNS + c) * 4;
            for k in 0..4 {
                // Uint8ClampedArray rounds half to even.
                rgba[o + k] = colour[k].clamp(0.0, 255.0).round_ties_even() as u8;
            }
        }
    }
    rgba
}

/// The spectrogram on its own thread.
pub(crate) fn spawn(pcm: Vec<f32>, rate: f64) -> Receiver<Arc<Vec<u8>>> {
    let (sender, receiver) = channel();
    std::thread::Builder::new()
        .name("spectrum".into())
        .spawn(move || {
            let _ = sender.send(Arc::new(spectrogram(&pcm, rate)));
        })
        .ok();
    receiver
}
