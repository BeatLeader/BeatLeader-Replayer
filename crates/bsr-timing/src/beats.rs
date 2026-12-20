// Dynamic-programming beat tracker after Ellis, "Beat Tracking by Dynamic Programming" (JNMR 2007), as librosa
// implements it, with a per-frame beat period so a tempo path can steer it.

pub(crate) const TIGHTNESS: f64 = 100.0;

pub(crate) fn local_score(envelope: &[f32], period: f64) -> Vec<f32> {
    let n = envelope.len() as f64;
    let mean = envelope.iter().map(|&v| v as f64).sum::<f64>() / n.max(1.0);
    let var = envelope
        .iter()
        .map(|&v| (v as f64 - mean).powi(2))
        .sum::<f64>()
        / n.max(1.0);
    let sd = var.sqrt().max(1e-9);
    let sigma = (period / 32.0).max(0.5);
    let radius = (3.0 * sigma).ceil() as isize;
    let kernel: Vec<f64> = (-radius..=radius)
        .map(|k| (-0.5 * (k as f64 / sigma).powi(2)).exp())
        .collect();
    (0..envelope.len() as isize)
        .map(|i| {
            let mut acc = 0.0;
            for (j, w) in kernel.iter().enumerate() {
                let s = i + j as isize - radius;
                if s >= 0 && (s as usize) < envelope.len() {
                    acc += w * envelope[s as usize] as f64;
                }
            }
            (acc / sd) as f32
        })
        .collect()
}

pub(crate) fn track(
    envelope: &[f32],
    period_at: impl Fn(usize) -> f64,
    tightness: f64,
) -> Vec<usize> {
    let n = envelope.len();
    if n < 4 {
        return Vec::new();
    }
    let p_mid = period_at(n / 2);
    let local = local_score(envelope, p_mid);
    let max_local = local.iter().cloned().fold(0f32, f32::max);
    let thresh = 0.01 * max_local;
    let mut cum = vec![0f64; n];
    let mut back = vec![-1isize; n];
    let mut first = true;
    let mut ln_gap: Vec<f64> = vec![0.0];
    for t in 0..n {
        let p = period_at(t);
        let lo = t as isize - (2.0 * p).round() as isize;
        let hi = t as isize - (p / 2.0).round() as isize;
        while ln_gap.len() <= (t as isize - lo) as usize {
            ln_gap.push((ln_gap.len() as f64).ln());
        }
        let ln_p = p.ln();
        let mut best = f64::MIN;
        let mut arg = -1isize;
        for tau in lo..=hi {
            let pen = -tightness * (ln_gap[(t as isize - tau) as usize] - ln_p).powi(2);
            let v = if tau >= 0 {
                cum[tau as usize] + pen
            } else {
                pen
            };
            if v > best {
                best = v;
                arg = tau;
            }
        }
        cum[t] = local[t] as f64
            + if arg == -1 && best == f64::MIN {
                0.0
            } else {
                best
            };
        if first && local[t] < thresh {
            back[t] = -1;
        } else {
            back[t] = if arg >= 0 { arg } else { -1 };
            first = false;
        }
    }
    let maxima: Vec<usize> = (1..n - 1)
        .filter(|&i| cum[i] > cum[i - 1] && cum[i] >= cum[i + 1])
        .collect();
    if maxima.is_empty() {
        return Vec::new();
    }
    let mut vals: Vec<f64> = maxima.iter().map(|&i| cum[i]).collect();
    vals.sort_by(|a, b| a.total_cmp(b));
    let med = vals[vals.len() / 2];
    let last = *maxima
        .iter()
        .rev()
        .find(|&&i| cum[i] >= 0.5 * med)
        .unwrap_or(&maxima[0]);
    let mut beats = vec![last];
    let mut b = back[last];
    while b >= 0 {
        beats.push(b as usize);
        b = back[b as usize];
    }
    beats.reverse();
    trim(&local, beats)
}

fn trim(local: &[f32], beats: Vec<usize>) -> Vec<usize> {
    if beats.len() < 3 {
        return beats;
    }
    let vals: Vec<f32> = beats.iter().map(|&b| local[b]).collect();
    let smooth: Vec<f32> = (0..vals.len())
        .map(|i| {
            let lo = i.saturating_sub(2);
            let hi = (i + 3).min(vals.len());
            vals[lo..hi].iter().sum::<f32>() / (hi - lo) as f32
        })
        .collect();
    let rms = (smooth.iter().map(|v| v * v).sum::<f32>() / smooth.len() as f32).sqrt();
    let th = 0.5 * rms;
    let start = smooth.iter().position(|&v| v >= th).unwrap_or(0);
    let end = smooth
        .iter()
        .rposition(|&v| v >= th)
        .unwrap_or(beats.len() - 1);
    beats[start..=end.max(start)].to_vec()
}

// Moves each beat to the strongest envelope peak within `radius` frames (sub-frame, parabolic).
pub(crate) fn refine(envelope: &[f32], beats: &[usize], radius: usize) -> Vec<f64> {
    beats
        .iter()
        .map(|&b| {
            let lo = b.saturating_sub(radius).max(1);
            let hi = (b + radius + 1).min(envelope.len().saturating_sub(1));
            if lo >= hi {
                return b as f64;
            }
            let mut m = lo;
            for i in lo..hi {
                if envelope[i] > envelope[m] {
                    m = i;
                }
            }
            m as f64 + crate::onset::parabolic(envelope[m - 1], envelope[m], envelope[m + 1])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_pulse_train() {
        let fps = 200.0;
        let p = 60.0 * fps / 128.0;
        let envelope: Vec<f32> = (0..(fps * 30.0) as usize)
            .map(|i| {
                let ph = ((i as f64 - 37.0) / p).rem_euclid(1.0);
                if ph.min(1.0 - ph) * p < 1.0 {
                    1.0
                } else {
                    0.02
                }
            })
            .collect();
        let beats = track(&envelope, |_| p, TIGHTNESS);
        assert!(beats.len() > 55, "{}", beats.len());
        for w in beats.windows(2) {
            let d = (w[1] - w[0]) as f64;
            assert!((d - p).abs() <= 1.5, "{d}");
        }
        let ph = ((beats[3] as f64 - 37.0) / p).rem_euclid(1.0);
        assert!(ph.min(1.0 - ph) * p <= 1.0);
    }
}
