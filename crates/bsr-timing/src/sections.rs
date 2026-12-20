// Songs that one BPM does not fit: plateaus of the tempo path become sections, each fitted like a whole steady song
// (fold sharpness, rounding), and each boundary moves to the beat of the new grid where the onsets switch grids.

use std::ops::Range;

use crate::grid::{
    fine_bins, fit_bpm, fold, fold_phase, fold_score, round_bpm, smooth_circ, Peaks,
};
use crate::onset::percentile;
use crate::tempo::Tempogram;
use crate::TempoRegion;

const MIN_SECTION_S: f64 = 8.0;
// path rows within this (relative) of a section's mean tempo belong to it
const SAME_TEMPO: f64 = 0.025;
// fitted neighbours closer than this are one section
const MERGE_REL: f64 = 0.003;
// a section keeps its own BPM only when the song's BPM folds its onsets this much (relative) less sharply
const SAME_AS_GLOBAL: f64 = 0.1;
// a section's fit ignores this much next to a boundary (the path's 6 s windows blur it)
const EDGE_TRIM_S: f64 = 2.0;
const BOUNDARY_SEARCH_S: f64 = 4.0;
const BOUNDARY_CONTEXT_S: f64 = 6.0;

struct Section {
    rows: Range<usize>,
    bpm: f64,
    // time of one of its beats
    phase: f64,
}

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn plateaus(tempogram: &Tempogram, path: &[f64]) -> Vec<Range<usize>> {
    let row_s = tempogram.hop as f64 / tempogram.fps;
    let tol = SAME_TEMPO.ln_1p();
    let mut segs: Vec<Range<usize>> = Vec::new();
    let (mut start, mut sum) = (0, 0.0);
    for (r, p) in path.iter().enumerate() {
        let l = p.ln();
        if r > start && (l - sum / (r - start) as f64).abs() > tol {
            segs.push(start..r);
            start = r;
            sum = 0.0;
        }
        sum += l;
    }
    segs.push(start..path.len());

    let min_rows = (MIN_SECTION_S / row_s).ceil() as usize;
    let med_energy = percentile(&tempogram.energy, 0.5);
    let tempo = |s: &Range<usize>| median(&path[s.clone()]);
    let energy =
        |s: &Range<usize>| tempogram.energy[s.clone()].iter().sum::<f32>() / s.len() as f32;
    loop {
        if segs.len() < 2 {
            break;
        }
        let weak = (0..segs.len())
            .filter(|&i| segs[i].len() < min_rows || energy(&segs[i]) < 0.25 * med_energy)
            .min_by_key(|&i| segs[i].len());
        let Some(i) = weak else {
            break;
        };
        let t = tempo(&segs[i]);
        let into = match (i.checked_sub(1), (i + 1 < segs.len()).then_some(i + 1)) {
            (Some(a), Some(b)) => {
                if (tempo(&segs[a]) / t).ln().abs() <= (tempo(&segs[b]) / t).ln().abs() {
                    a
                } else {
                    b
                }
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        let (lo, hi) = (i.min(into), i.max(into));
        segs[lo] = segs[lo].start..segs[hi].end;
        segs.remove(hi);
        let mut k = 1;
        while k < segs.len() {
            if (tempo(&segs[k]) / tempo(&segs[k - 1])).ln().abs() <= tol {
                segs[k - 1] = segs[k - 1].start..segs[k].end;
                segs.remove(k);
            } else {
                k += 1;
            }
        }
    }
    segs
}

struct Fitter<'a> {
    envelope: &'a [f32],
    peaks: &'a Peaks,
    fps: f64,
    tempogram: &'a Tempogram,
    path: &'a [f64],
    global_bpm: f64,
}

fn fit(fitter: &Fitter, rows: Range<usize>) -> Section {
    let (envelope, fps) = (fitter.envelope, fitter.fps);
    let row_s = fitter.tempogram.hop as f64 / fps;
    let first = rows.start == 0;
    let last = rows.end >= fitter.path.len();
    let t0 = rows.start as f64 * row_s + if first { 0.0 } else { EDGE_TRIM_S };
    let t1 = if last {
        envelope.len() as f64 / fps
    } else {
        rows.end as f64 * row_s - EDGE_TRIM_S
    };
    let (t0, t1) = if t1 - t0 < 4.0 {
        (rows.start as f64 * row_s, rows.end as f64 * row_s)
    } else {
        (t0, t1)
    };
    let range =
        ((t0 * fps) as usize).min(envelope.len())..((t1 * fps) as usize).min(envelope.len());
    let center = median(&fitter.path[rows.clone()]);
    let (fitted, score) = fit_bpm(fitter.peaks, fps, center, 0.03, &range);
    let mut bpm = round_bpm(fitter.peaks, fps, fitted, score, &range);
    // a section the song's own BPM explains about as well is not a tempo change (path wobble, a breakdown)
    if fold_score(
        fitter.peaks,
        fps,
        fitter.global_bpm,
        fine_bins(fitter.global_bpm),
        0.003,
        &range,
    ) >= (1.0 - SAME_AS_GLOBAL) * score
    {
        bpm = fitter.global_bpm;
    }
    let period = 60.0 / bpm;
    let nb = fine_bins(bpm);
    let h = smooth_circ(
        &fold(envelope, fps, period, nb, range),
        0.003 / period * nb as f64,
    );
    let top = (0..nb).max_by(|&a, &b| h[a].total_cmp(&h[b])).unwrap_or(0);
    let phase = fold_phase(&h, top as f64 / nb as f64, 0.0) * period;
    Section { rows, bpm, phase }
}

fn strength_at(envelope: &[f32], fps: f64, t: f64) -> f32 {
    let c = (t * fps).round() as isize;
    (c - 2..=c + 2)
        .filter(|&i| i >= 0 && (i as usize) < envelope.len())
        .map(|i| envelope[i as usize])
        .fold(0.0, f32::max)
}

// Beats of a grid (period, one beat time) inside [t0, t1).
fn grid_beats(period: f64, phase: f64, t0: f64, t1: f64) -> impl Iterator<Item = f64> {
    let first = ((t0 - phase) / period).ceil() as i64;
    (first..)
        .map(move |k| phase + k as f64 * period)
        .take_while(move |&t| t < t1)
}

// The beat of `next`'s grid near `t` where switching from `prev`'s grid best explains the onsets around it.
fn boundary(envelope: &[f32], fps: f64, prev: &Section, next: &Section, t: f64, after: f64) -> f64 {
    let (pp, np) = (60.0 / prev.bpm, 60.0 / next.bpm);
    let lo = ((t - 2.0 * BOUNDARY_CONTEXT_S).max(0.0) * fps) as usize;
    let hi = (((t + 2.0 * BOUNDARY_CONTEXT_S) * fps) as usize).min(envelope.len());
    let mean = if hi > lo {
        envelope[lo..hi].iter().sum::<f32>() / (hi - lo) as f32
    } else {
        0.0
    };
    let side = |period: f64, phase: f64, a: f64, b: f64| -> f32 {
        grid_beats(period, phase, a, b)
            .map(|g| strength_at(envelope, fps, g) - mean)
            .sum()
    };
    let mut best = (f32::MIN, t);
    for c in grid_beats(
        np,
        next.phase,
        (t - BOUNDARY_SEARCH_S).max(after),
        t + BOUNDARY_SEARCH_S,
    ) {
        let s = side(pp, prev.phase, c - BOUNDARY_CONTEXT_S, c)
            + side(np, next.phase, c, c + BOUNDARY_CONTEXT_S);
        if s > best.0 {
            best = (s, c);
        }
    }
    best.1
}

pub(crate) fn regions(
    envelope: &[f32],
    peaks: &Peaks,
    fps: f64,
    tempogram: &Tempogram,
    path: &[f64],
    global_bpm: f64,
) -> Option<Vec<TempoRegion>> {
    let fitter = Fitter {
        envelope,
        peaks,
        fps,
        tempogram,
        path,
        global_bpm,
    };
    let mut secs: Vec<Section> = plateaus(tempogram, path)
        .into_iter()
        .map(|rows| fit(&fitter, rows))
        .collect();
    let mut k = 1;
    while k < secs.len() {
        if (secs[k].bpm / secs[k - 1].bpm - 1.0).abs() < MERGE_REL {
            let rows = secs[k - 1].rows.start..secs[k].rows.end;
            secs[k - 1] = fit(&fitter, rows);
            secs.remove(k);
            k = 1;
        } else {
            k += 1;
        }
    }
    if secs.len() < 2 {
        return None;
    }
    let row_s = tempogram.hop as f64 / fps;
    let p0 = 60.0 / secs[0].bpm;
    let first = secs[0].phase - (secs[0].phase / p0).floor() * p0;
    let mut regions = vec![TempoRegion {
        start_time: first,
        start_beat: 0.0,
        bpm: secs[0].bpm,
    }];
    for k in 1..secs.len() {
        let prev = *regions.last().unwrap();
        let t = secs[k].rows.start as f64 * row_s;
        let c = boundary(
            envelope,
            fps,
            &secs[k - 1],
            &secs[k],
            t,
            prev.start_time + 1.0,
        );
        let beat = prev.start_beat + (c - prev.start_time) * prev.bpm / 60.0;
        // the new grid starts on a whole beat; a change between beats of the old grid skips ahead
        let start_beat = if beat - beat.floor() < 0.05 {
            beat.floor()
        } else {
            beat.ceil()
        };
        regions.push(TempoRegion {
            start_time: c,
            start_beat,
            bpm: secs[k].bpm,
        });
    }
    Some(regions)
}

pub(crate) fn dominant_bpm(regions: &[TempoRegion], duration: f64) -> f64 {
    let mut totals: Vec<(f64, f64)> = Vec::new();
    for (i, r) in regions.iter().enumerate() {
        let start = if i == 0 { 0.0 } else { r.start_time };
        let end = regions.get(i + 1).map_or(duration, |n| n.start_time);
        match totals.iter_mut().find(|t| (t.0 - r.bpm).abs() < 1e-9) {
            Some(t) => t.1 += end - start,
            None => totals.push((r.bpm, end - start)),
        }
    }
    totals
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(regions[0].bpm, |t| t.0)
}
