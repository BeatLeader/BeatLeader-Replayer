#[derive(Clone, Copy)]
pub enum Hit {
    Kick,
    Snare,
    Hat,
}

pub fn render(events: &[(f64, Hit)], len_s: f64, sr: u32) -> Vec<f32> {
    let srf = sr as f64;
    let mut out = vec![0f32; (len_s * srf) as usize];
    let mut seed = 0x2545_f491u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
    };
    for s in out.iter_mut() {
        *s = noise() * 0.002;
    }
    for &(t, hit) in events {
        let start = (t * srf).round() as usize;
        let (len, amp) = match hit {
            Hit::Kick => (0.25, 0.8),
            Hit::Snare => (0.2, 0.5),
            Hit::Hat => (0.06, 0.25),
        };
        let mut phase = 0f64;
        let mut prev = 0f32;
        for k in 0..(len * srf) as usize {
            let Some(s) = out.get_mut(start + k) else {
                break;
            };
            let x = k as f64 / srf;
            let v = match hit {
                Hit::Kick => {
                    phase += std::f64::consts::TAU * (50.0 + 90.0 * (-x / 0.03).exp()) / srf;
                    (phase.sin() * (-x / 0.08).exp()) as f32
                }
                Hit::Snare => {
                    let n = noise();
                    ((-x / 0.06).exp() as f32)
                        * (0.7 * n + 0.3 * (x * 200.0 * std::f64::consts::TAU).sin() as f32)
                }
                Hit::Hat => {
                    let n = noise();
                    let hp = n - prev;
                    prev = n;
                    ((-x / 0.02).exp() as f32) * hp
                }
            };
            *s += v * amp;
        }
    }
    out
}

pub fn clicks(times: &[f64], len_s: f64, sr: u32) -> Vec<f32> {
    let ev: Vec<(f64, Hit)> = times
        .iter()
        .flat_map(|&t| [(t, Hit::Kick), (t, Hit::Hat)])
        .collect();
    render(&ev, len_s, sr)
}

// Kick on even beats, snare on odd beats, hats on every beat and between beats (at `offbeat` of the beat length).
pub fn drum_loop(beats: &[f64], offbeat: f64, sr: u32) -> Vec<f32> {
    let mut ev = Vec::new();
    for (i, w) in beats.windows(2).enumerate() {
        let (t, next) = (w[0], w[1]);
        ev.push((t, if i % 2 == 0 { Hit::Kick } else { Hit::Snare }));
        ev.push((t, Hit::Hat));
        ev.push((t + (next - t) * offbeat, Hit::Hat));
    }
    let len = beats.last().copied().unwrap_or(0.0) + 2.0;
    render(&ev, len, sr)
}

pub fn steady_beats(bpm: f64, first: f64, count: usize) -> Vec<f64> {
    (0..count).map(|i| first + i as f64 * 60.0 / bpm).collect()
}
