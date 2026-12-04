use super::{Kernel, Source, Wsola};

struct Tone {
    rate: f64,
    hz: f64,
    frames: i64,
}

impl Source for Tone {
    fn frame(&self, i: i64) -> Option<[f32; 2]> {
        if i >= self.frames {
            return None;
        }
        let v = if i < 0 {
            0.0
        } else {
            (2.0 * std::f64::consts::PI * self.hz * i as f64 / self.rate).sin() as f32
        };
        Some([v, v])
    }
}

/// Zero crossings per second (twice the frequency).
fn crossings(samples: &[f32], rate: f64) -> f64 {
    let n = samples
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count();
    n as f64 / (samples.len() as f64 / rate)
}

#[test]
fn resampled_keeps_the_tone() {
    let source = Tone {
        rate: 44100.0,
        hz: 1000.0,
        frames: 441000,
    };
    let kernel = Kernel::new();
    let step = 44100.0 / 48000.0;
    let out: Vec<f32> = (0..48000)
        .map(|n| {
            kernel
                .read(&source, 1000.0 + n as f64 * step, step)
                .unwrap()[0]
        })
        .collect();
    let hz = crossings(&out, 48000.0) / 2.0;
    assert!((hz - 1000.0).abs() < 2.0, "{hz}");
    let peak = out.iter().fold(0f32, |a, b| a.max(b.abs()));
    assert!((peak - 1.0).abs() < 0.01, "{peak}");
    // at 2x speed the tone doubles (the pitch moves) and stays clean
    let double_step = 2.0 * step;
    let out: Vec<f32> = (0..24000)
        .map(|n| {
            kernel
                .read(&source, 1000.0 + n as f64 * double_step, double_step)
                .unwrap()[0]
        })
        .collect();
    assert!((crossings(&out, 48000.0) / 2.0 - 2000.0).abs() < 4.0);
}

#[test]
fn stretched_keeps_the_pitch() {
    let source = Tone {
        rate: 44100.0,
        hz: 440.0,
        frames: 441000,
    };
    for tempo in [0.5, 1.5, 2.0] {
        let mut wsola = Wsola::new(44100.0, tempo, 0.0);
        let out: Vec<f32> = (0..44100)
            .map(|j| wsola.frame(&source, j).unwrap()[0])
            .collect();
        let hz = crossings(&out[4410..], 44100.0) / 2.0;
        assert!((hz - 440.0).abs() < 6.0, "tempo {tempo}: {hz} Hz");
    }
    // a stall: past the decoded part
    let short = Tone {
        rate: 44100.0,
        hz: 440.0,
        frames: 2000,
    };
    let mut wsola = Wsola::new(44100.0, 1.5, 0.0);
    assert!((0..4000)
        .map(|j| wsola.frame(&short, j))
        .any(|f| f.is_none()));
}
