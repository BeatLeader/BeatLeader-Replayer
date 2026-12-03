//! The classic audio columns' levels over a stretch of a song: the JS player's (an emulation of its AnalyserNode on the
//! song's samples) beside the classic shader's mapping of the engine's spectrogram bands (`level`) and the first
//! mapping (`old`: 0.7 x the two bands' sum). Prints the mean level and the share of columns at the top per 0.5 s,
//! per-column means, how much the columns move, and bins 4, 12 and 20 over the first two seconds.
//!
//!   cargo run --release -p bsr-game --example classic_columns -- <map zip> <bsor> <from s> <seconds>

use std::io::Cursor;

/// Web Audio's AnalyserNode: fftSize 64, Blackman window, smoothing 0.8, -100 .. -30 dB to a byte.
struct Analyser {
    prev: [f64; 32],
}

impl Analyser {
    fn levels(&mut self, mono: &[f32], end: usize) -> [f64; 32] {
        const N: usize = 64;
        let mut out = [0.0; 32];
        if end < N {
            return out;
        }
        let x = &mono[end - N..end];
        for k in 0..32 {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (n, &s) in x.iter().enumerate() {
                let a = 2.0 * std::f64::consts::PI * n as f64 / N as f64;
                let w = 0.42 - 0.5 * a.cos() + 0.08 * (2.0 * a).cos();
                let ph = -2.0 * std::f64::consts::PI * (k * n) as f64 / N as f64;
                re += s as f64 * w * ph.cos();
                im += s as f64 * w * ph.sin();
            }
            let mag = (re * re + im * im).sqrt() / N as f64;
            self.prev[k] = 0.8 * self.prev[k] + 0.2 * mag;
            let db = 20.0 * self.prev[k].max(1e-12).log10();
            out[k] = ((255.0 * (db + 100.0) / 70.0).floor().clamp(0.0, 255.0)) / 256.0;
        }
        out
    }
}

/// shaders/classic.wgsl's column level: the two ProcessedSamples bands back to GetSpectrumData magnitudes, scaled to
/// the analyser's (GAIN: its Blackman over 64 samples against the game's Blackman-Harris over 128), their power summed
/// into the analyser's twice-as-wide bin, then its byte mapping.
fn level(b: &[f32; 64], bin: usize) -> f64 {
    const GAIN: f64 = 0.47;
    let s = |i: usize| (((b[i] as f64).max(0.0) / (i as f64 + 1.0)).exp() - 1.0) / 2.5;
    let (a, b) = (s(2 * bin), s(2 * bin + 1));
    let mag = GAIN * (a * a + b * b).sqrt();
    let db = 20.0 * mag.max(1e-12).log10();
    (255.0 * (db + 100.0) / 70.0).clamp(0.0, 255.0) / 256.0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (zip, bsor) = (&args[1], &args[2]);
    let from: f32 = args.get(3).map_or(60.0, |v| v.parse().unwrap());
    let secs: f32 = args.get(4).map_or(5.0, |v| v.parse().unwrap());
    let entries = bsr_format::zip::read_zip(&std::fs::read(zip).expect("zip")).expect("zip");
    let song = entries.iter().find(|e| e.name.to_lowercase().ends_with(".egg") || e.name.to_lowercase().ends_with(".ogg")).expect("song entry");
    let mut r = lewton::inside_ogg::OggStreamReader::new(Cursor::new(&song.data)).expect("ogg");
    let channels = r.ident_hdr.audio_channels.max(1) as usize;
    let rate = r.ident_hdr.audio_sample_rate as f32;
    let (mut ch0, mut mono) = (Vec::new(), Vec::new());
    while let Some(p) = r.read_dec_packet_itl().expect("decode") {
        for f in p.chunks_exact(channels) {
            ch0.push(f[0] as f32 / 32768.0);
            mono.push(f.iter().map(|&s| s as f32).sum::<f32>() / channels as f32 / 32768.0);
        }
    }
    let replay = bsr_format::bsor::decode(&std::fs::read(bsor).expect("bsor")).expect("bsor");
    let track = bsr_game::ReplayTrack::new(&replay);
    let mut spec = bsr_game::spectrogram::Spectrogram::new();
    spec.set_pcm(ch0, rate, true);
    let mut an = Analyser { prev: [0.0; 32] };
    // the analyser's smoothing warms up over the second before
    let (mut sums, mut n) = ([[0.0f64; 32]; 3], 0usize);
    let (mut sq, mut steps, mut prev) = ([[0.0f64; 32]; 3], [0.0f64; 3], None::<[[f64; 32]; 3]>);
    let mut trace = Vec::new();
    let mut window = ([0.0f64; 3], [0usize; 3], 0usize);
    println!("{:>7} | {:>23} | {:>23} | {:>23}", "time", "master mean / at top", "level (now) mean / top", "old mean / top");
    let mut k = 0;
    loop {
        let t = from - 1.0 + k as f32 / 60.0;
        if t > from + secs {
            break;
        }
        let m = an.levels(&mono, (t * rate) as usize);
        if t >= from {
            let b = *spec.at(t, &track.times, track.time_scale);
            let cols: [[f64; 32]; 3] = [m, std::array::from_fn(|c| level(&b, c)), std::array::from_fn(|c| (0.7 * (b[2 * c] + b[2 * c + 1]) as f64).clamp(0.0, 1.0))];
            for v in 0..3 {
                for c in 0..32 {
                    sums[v][c] += cols[v][c];
                    sq[v][c] += cols[v][c] * cols[v][c];
                    window.0[v] += cols[v][c] / 32.0;
                    window.1[v] += (cols[v][c] >= 0.99) as usize;
                    if let Some(p) = &prev {
                        steps[v] += (cols[v][c] - p[v][c]).abs() / 32.0;
                    }
                }
            }
            if n % 6 == 0 && t < from + 2.0 {
                trace.push((t, [4, 12, 20].map(|c| [cols[0][c], cols[1][c], cols[2][c]])));
            }
            prev = Some(cols);
            n += 1;
            window.2 += 1;
            if window.2 == 30 {
                let f = |v: usize| format!("{:>10.2} / {:>9.0}%", window.0[v] / 30.0, window.1[v] as f64 / (30.0 * 32.0) * 100.0);
                println!("{:>7.2} | {} | {} | {}", t, f(0), f(1), f(2));
                window = ([0.0; 3], [0; 3], 0);
            }
        }
        k += 1;
    }
    let n = n.max(1) as f64;
    for (v, name) in ["master", "level", "old"].iter().enumerate() {
        let means: Vec<String> = sums[v].iter().map(|s| format!("{:.2}", s / n)).collect();
        println!("{name:>6} per column (bin 0 .. 31): {}", means.join(" "));
    }
    for (v, name) in ["master", "level", "old"].iter().enumerate() {
        let sd = (0..32).map(|c| (sq[v][c] / n - (sums[v][c] / n).powi(2)).max(0.0).sqrt()).sum::<f64>() / 32.0;
        println!("{name:>6} movement: standard deviation {sd:.3}, change per frame {:.4}", steps[v] / (n - 1.0).max(1.0));
    }
    println!("{:>7} | {:>20} | {:>20} | {:>20}   (master / level / old)", "time", "bin 4", "bin 12", "bin 20");
    for (t, b) in trace {
        let f = |x: [f64; 3]| format!("{:.2} / {:.2} / {:.2}", x[0], x[1], x[2]);
        println!("{:>7.2} | {:>20} | {:>20} | {:>20}", t, f(b[0]), f(b[1]), f(b[2]));
    }
}
