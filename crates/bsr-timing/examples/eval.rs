// Accuracy evaluation of bsr-timing against real maps.
//   eval ingest <cache dir> <hash> <difficulty>   map zip on stdin -> <hash>.ana (analysis) + <hash>.gt.json (truth)
//   eval score <cache dir> <corpus.jsonl> <out.jsonl>   guess_timing on every cached map, one JSON line of metrics each
// Zips and audio stay in memory; only the analysis envelopes and the map's timing are cached.
#![recursion_limit = "256"]

use std::io::{Read, Write};
use std::path::Path;
use std::time::Instant;

use bsr_format::beatmap::NoteKind;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::BpmTimeline;
use bsr_timing::{
    analyze, guess_timing, snap_ladder_retime, Band, Onset, SongAnalysis, TimingGuess,
};
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("ingest") if args.len() == 4 => ingest(Path::new(&args[1]), &args[2], &args[3]),
        Some("score") if args.len() == 4 => score(Path::new(&args[1]), Path::new(&args[2]), Path::new(&args[3])),
        _ => Err("usage: eval ingest <dir> <hash> <diff> < zip | eval score <dir> <corpus.jsonl> <out.jsonl>".into()),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn decode(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let mut r = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes))
        .map_err(|e| e.to_string())?;
    let ch = r.ident_hdr.audio_channels.max(1) as usize;
    let sr = r.ident_hdr.audio_sample_rate;
    let mut mono = Vec::new();
    while let Some(p) = r.read_dec_packet_itl().map_err(|e| e.to_string())? {
        for f in p.chunks(ch) {
            mono.push(f.iter().map(|&s| s as f32).sum::<f32>() / (ch as f32 * 32768.0));
        }
    }
    Ok((mono, sr))
}

fn editor_changes(raw: &[u8], base: f64) -> Vec<(f64, f64)> {
    let raw = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw);
    let Ok(v) = serde_json::from_slice::<Value>(raw) else {
        return Vec::new();
    };
    let list = v
        .get("_customData")
        .and_then(|c| c.get("_BPMChanges").or_else(|| c.get("_bpmChanges")))
        .or_else(|| v.get("_BPMChanges"))
        .and_then(Value::as_array);
    let mut out: Vec<(f64, f64)> = list
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let t = e.get("_time")?.as_f64()?;
            let b = e.get("_BPM").or_else(|| e.get("_bpm"))?.as_f64()?;
            (b > 0.0 && t >= 0.0).then_some((t * 60.0 / base, b))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn ingest(dir: &Path, hash: &str, diff: &str) -> Result<(), String> {
    let mut zip = Vec::new();
    std::io::stdin()
        .read_to_end(&mut zip)
        .map_err(|e| e.to_string())?;
    let files = MapFiles::from_entries(read_zip(&zip).map_err(|e| format!("{e:?}"))?);
    drop(zip);
    let info = files.info().ok_or("no info")?.map_err(|e| e.to_string())?;
    let mut chosen = None;
    for d in [diff, "ExpertPlus", "Expert", "Hard", "Normal", "Easy"] {
        if let Ok(Some(m)) = files.load("Standard", d) {
            chosen = Some(m);
            break;
        }
    }
    if chosen.is_none() {
        'sets: for set in &info.difficulty_sets {
            for d in set.difficulties.iter().rev() {
                if let Ok(Some(m)) = files.load(&set.characteristic, &d.difficulty) {
                    chosen = Some(m);
                    break 'sets;
                }
            }
        }
    }
    let map = chosen.ok_or("no loadable difficulty")?;
    let timeline = BpmTimeline::new(&map.beatmap, info.beats_per_minute);
    let mut beats: Vec<f32> = map
        .beatmap
        .notes
        .iter()
        .filter(|n| n.kind == NoteKind::Note && !n.fake)
        .map(|n| n.beat)
        .collect();
    beats.sort_by(f32::total_cmp);
    let notes: Vec<f64> = beats
        .iter()
        .map(|&b| (timeline.beat_to_time(b) as f64 * 1e5).round() / 1e5)
        .collect();
    let editor = files
        .resolve(&map.difficulty.beatmap_filename)
        .map(|e| editor_changes(&e.data, info.beats_per_minute as f64))
        .unwrap_or_default();
    let song = files.song_entry(&info).ok_or("no song file")?;
    let t = Instant::now();
    let (mono, sr) = decode(&song.data)?;
    let decode_ms = t.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let a = analyze(&mono, sr);
    let analyze_ms = t.elapsed().as_secs_f64() * 1e3;
    write_analysis(&dir.join(format!("{hash}.ana")), &a).map_err(|e| e.to_string())?;
    let regions: Vec<[f64; 3]> = timeline
        .regions
        .iter()
        .map(|r| [r.start_time as f64, r.start_beat as f64, r.bpm as f64])
        .collect();
    let gt = json!({
        "hash": hash,
        "song": info.song_name,
        "author": info.song_author_name,
        "info_bpm": info.beats_per_minute,
        "version": format!("{:?}", map.beatmap.version),
        "diff": map.difficulty.difficulty,
        "start_bpm": timeline.start_bpm,
        "regions": regions,
        "editor": editor,
        "notes": notes,
        "audio_seconds": mono.len() as f64 / sr as f64,
        "sample_rate": sr,
        "decode_ms": decode_ms,
        "analyze_ms": analyze_ms,
    });
    std::fs::write(dir.join(format!("{hash}.gt.json")), gt.to_string())
        .map_err(|e| e.to_string())?;
    println!(
        "{hash} {:.1}s sr {sr} decode {decode_ms:.0} ms analyze {analyze_ms:.0} ms notes {} regions {} editor {}",
        mono.len() as f64 / sr as f64,
        notes.len(),
        timeline.regions.len(),
        editor.len()
    );
    Ok(())
}

fn write_analysis(path: &Path, a: &SongAnalysis) -> std::io::Result<()> {
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"BSRT");
    b.extend_from_slice(&a.sample_rate.to_le_bytes());
    b.extend_from_slice(&a.duration.to_le_bytes());
    b.extend_from_slice(&a.hop.to_le_bytes());
    b.extend_from_slice(&(a.onset_strength.len() as u32).to_le_bytes());
    for env in [
        &a.onset_strength,
        &a.band_strength[0],
        &a.band_strength[1],
        &a.band_strength[2],
    ] {
        let max = env.iter().cloned().fold(1e-9f32, f32::max);
        b.extend_from_slice(&max.to_le_bytes());
        for v in env.iter() {
            b.extend_from_slice(
                &(((v / max).clamp(0.0, 1.0) * 65535.0).round() as u16).to_le_bytes(),
            );
        }
    }
    b.extend_from_slice(&(a.onsets.len() as u32).to_le_bytes());
    for o in &a.onsets {
        b.extend_from_slice(&o.time.to_le_bytes());
        b.extend_from_slice(&o.strength.to_le_bytes());
        b.push(o.band as u8);
    }
    std::fs::File::create(path)?.write_all(&b)
}

fn read_analysis(path: &Path) -> Option<SongAnalysis> {
    let b = std::fs::read(path).ok()?;
    let mut p = 4usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = b.get(p..p + n)?;
        p += n;
        Some(s)
    };
    if b.get(0..4)? != b"BSRT" {
        return None;
    }
    let sample_rate = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let duration = f64::from_le_bytes(take(8)?.try_into().ok()?);
    let hop = f64::from_le_bytes(take(8)?.try_into().ok()?);
    let frames = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    let mut envs: Vec<Vec<f32>> = Vec::new();
    for _ in 0..4 {
        let max = f32::from_le_bytes(take(4)?.try_into().ok()?);
        let raw = take(frames * 2)?;
        envs.push(
            raw.chunks(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]) as f32 / 65535.0 * max)
                .collect(),
        );
    }
    let count = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
    let mut onsets = Vec::with_capacity(count);
    for _ in 0..count {
        let time = f64::from_le_bytes(take(8)?.try_into().ok()?);
        let strength = f32::from_le_bytes(take(4)?.try_into().ok()?);
        let band = [Band::Low, Band::Mid, Band::High][take(1)?[0].min(2) as usize];
        onsets.push(Onset {
            time,
            strength,
            band,
        });
    }
    let high = envs.pop()?;
    let mid = envs.pop()?;
    let low = envs.pop()?;
    let full = envs.pop()?;
    Some(SongAnalysis {
        sample_rate,
        duration,
        hop,
        onset_strength: full,
        band_strength: [low, mid, high],
        onsets,
        peaks_per_second: 0.0,
        peaks: Vec::new(),
    })
}

#[derive(Clone, Copy, Debug)]
struct Region {
    time: f64,
    beat: f64,
    bpm: f64,
}

// The game's BpmTimeProcessor lookups (region 0 also covers everything before it).
struct Tempo {
    regions: Vec<Region>,
}

impl Tempo {
    fn by(&self, past: impl Fn(&Region) -> bool) -> Region {
        let mut cur = self.regions[0];
        for (i, r) in self.regions.iter().enumerate() {
            if i > 0 && past(r) {
                break;
            }
            cur = *r;
        }
        cur
    }

    fn at(&self, t: f64) -> Region {
        self.by(|r| r.time > t)
    }

    fn time_to_beat(&self, t: f64) -> f64 {
        let r = self.at(t);
        r.beat + (t - r.time) * r.bpm / 60.0
    }

    fn beat_to_time(&self, b: f64) -> f64 {
        let r = self.by(|r| r.beat >= b);
        r.time + (b - r.beat) * 60.0 / r.bpm
    }

    fn bpm_at(&self, t: f64) -> f64 {
        self.at(t).bpm
    }

    fn from_guess(g: &TimingGuess) -> Tempo {
        Tempo {
            regions: g
                .regions
                .iter()
                .map(|r| Region {
                    time: r.start_time,
                    beat: r.start_beat,
                    bpm: r.bpm,
                })
                .collect(),
        }
    }

    // ChroMapper / MediocreMapper v2 BPM changes: each change restarts the grid on a whole beat at its time.
    fn from_editor(base: f64, changes: &[(f64, f64)]) -> Tempo {
        let mut regions = vec![Region {
            time: 0.0,
            beat: 0.0,
            bpm: base,
        }];
        for &(t, b) in changes {
            if t <= 1e-6 {
                regions[0].bpm = b;
                continue;
            }
            let prev = *regions.last().unwrap();
            let beat = (prev.beat + (t - prev.time) * prev.bpm / 60.0).round();
            regions.push(Region {
                time: t,
                beat,
                bpm: b,
            });
        }
        Tempo { regions }
    }

    // seconds per distinct BPM (rounded to 0.01) inside [t0, t1]
    fn bpm_durations(&self, t0: f64, t1: f64) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (i, r) in self.regions.iter().enumerate() {
            let s = if i == 0 { t0 } else { r.time.max(t0) };
            let e = self.regions.get(i + 1).map_or(t1, |n| n.time.min(t1));
            if e <= s {
                continue;
            }
            let key = (r.bpm * 100.0).round() / 100.0;
            match out.iter_mut().find(|x| (x.0 - key).abs() < 1e-6) {
                Some(x) => x.1 += e - s,
                None => out.push((key, e - s)),
            }
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }
}

fn on_grid(t: f64, tempo: &Tempo, tol: f64) -> bool {
    let beat_len = 60.0 / tempo.bpm_at(t);
    let b = tempo.time_to_beat(t);
    [4.0, 3.0].iter().any(|d| {
        let x = b * d;
        (x - x.round()).abs() / d * beat_len <= tol
    })
}

fn wrap(x: f64, p: f64) -> f64 {
    x - (x / p).round() * p
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn metrics(gt: &Value, a: &SongAnalysis) -> Value {
    let notes_all: Vec<f64> = gt["notes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    let mut notes: Vec<f64> = Vec::new();
    for t in notes_all {
        if notes.last().is_none_or(|l| t - l > 0.001) {
            notes.push(t);
        }
    }
    let t = Instant::now();
    let g = guess_timing(a);
    let guess_ms = t.elapsed().as_secs_f64() * 1e3;
    let ours = Tempo::from_guess(&g);
    let regions: Vec<Region> = gt["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| Region {
            time: r[0].as_f64().unwrap(),
            beat: r[1].as_f64().unwrap(),
            bpm: r[2].as_f64().unwrap(),
        })
        .collect();
    let info_bpm = gt["info_bpm"].as_f64().unwrap();
    let game = Tempo {
        regions: if regions.is_empty() {
            vec![Region {
                time: 0.0,
                beat: 0.0,
                bpm: gt["start_bpm"].as_f64().unwrap_or(info_bpm),
            }]
        } else {
            regions
        },
    };
    let editor_changes: Vec<(f64, f64)> = gt["editor"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|e| (e[0].as_f64().unwrap(), e[1].as_f64().unwrap()))
                .collect()
        })
        .unwrap_or_default();
    let (t0, t1) = match (notes.first(), notes.last()) {
        (Some(&a), Some(&b)) if b > a => (a, b),
        _ => (0.0, a.duration),
    };
    let game_bpms = game.bpm_durations(t0, t1);
    let editor =
        (!editor_changes.is_empty()).then(|| Tempo::from_editor(info_bpm, &editor_changes));
    let editor_bpms = editor
        .as_ref()
        .map(|e| e.bpm_durations(t0, t1))
        .unwrap_or_default();
    let game_variable = game_bpms.len() > 1;
    let editor_variable = editor_bpms.len() > 1
        || editor_bpms
            .first()
            .is_some_and(|b| (b.0 - info_bpm).abs() > 0.01);
    let (truth, truth_kind) = if game_variable {
        (&game, "game")
    } else if editor_variable {
        (editor.as_ref().unwrap(), "editor")
    } else {
        (&game, "game")
    };
    let truth_bpms = truth.bpm_durations(t0, t1);
    let truth_bpm = truth_bpms.first().map_or(info_bpm, |b| b.0);

    let mut phase_errs = Vec::new();
    let k0 = truth.time_to_beat(t0).ceil() as i64;
    let k1 = truth.time_to_beat(t1).floor() as i64;
    let stride = ((k1 - k0) / 400).max(1);
    let mut k = k0;
    while k <= k1 {
        let tb = truth.beat_to_time(k as f64);
        let x = ours.time_to_beat(tb);
        let gtime = ours.beat_to_time(x.round());
        phase_errs.push(wrap(gtime - tb, 60.0 / truth.bpm_at(tb)));
        k += stride;
    }
    let phase_abs_share = |tol: f64| {
        phase_errs.iter().filter(|e| e.abs() <= tol).count() as f64 / phase_errs.len().max(1) as f64
    };
    let phase_10 = phase_abs_share(0.010);
    let phase_ms = median(&mut phase_errs.clone()) * 1e3;

    let share = |tempo: &Tempo| {
        notes.iter().filter(|&&t| on_grid(t, tempo, 0.010)).count() as f64
            / notes.len().max(1) as f64
    };
    let ours_share = share(&ours);
    let game_share = share(&game);
    let truth_share = share(truth);
    // the best of our grid and its double / half (both beat parities): what picking the right octave gives
    let scaled = |f: f64, shift: f64| Tempo {
        regions: ours
            .regions
            .iter()
            .map(|r| Region {
                time: r.time,
                beat: r.beat * f + shift,
                bpm: r.bpm * f,
            })
            .collect(),
    };
    let octave_share = [scaled(2.0, 0.0), scaled(0.5, 0.0), scaled(0.5, 0.5)]
        .iter()
        .map(share)
        .fold(ours_share, f64::max);

    let (mut exact, mut folded, mut n) = (0, 0, 0);
    let mut t = t0;
    while t <= t1 {
        let r = ours.bpm_at(t) / truth.bpm_at(t);
        if (r - 1.0).abs() <= 0.01 {
            exact += 1;
        }
        let f = r / 2f64.powf(r.log2().round());
        if (f - 1.0).abs() <= 0.01 {
            folded += 1;
        }
        n += 1;
        t += 0.5;
    }
    let curve_exact = exact as f64 / n.max(1) as f64;
    let curve_folded = folded as f64 / n.max(1) as f64;

    let changes = |tempo: &Tempo, rel: f64| -> Vec<f64> {
        tempo
            .regions
            .windows(2)
            .filter(|w| {
                w[1].time > t0 && w[1].time < t1 && (w[1].bpm / w[0].bpm - 1.0).abs() >= rel
            })
            .map(|w| w[1].time)
            .collect()
    };
    let truth_changes = changes(truth, 0.03);
    let our_changes = changes(&ours, 0.0);
    let hit = |x: &[f64], y: &[f64]| {
        x.iter()
            .filter(|a| y.iter().any(|b| (*a - b).abs() <= 2.0))
            .count()
    };
    let recall_hits = hit(&truth_changes, &our_changes);
    let precision_hits = hit(&our_changes, &truth_changes);

    let (mut r_same, mut r_moved, mut r_none) = (0, 0, 0);
    let mut moved = Vec::new();
    let mut divisions = [0usize; 13];
    for (i, &t) in notes.iter().enumerate() {
        let reg = truth.at(t);
        let beat_len = 60.0 / reg.bpm;
        let origin = reg.time - (reg.beat - reg.beat.floor()) * beat_len;
        let prev = i.checked_sub(1).map(|j| notes[j]);
        let next = notes.get(i + 1).copied();
        match snap_ladder_retime(a, t, origin, beat_len, prev, next) {
            None => r_none += 1,
            Some(r) => {
                let li = bsr_timing::LADDER
                    .iter()
                    .position(|&d| d == r.division)
                    .unwrap_or(12);
                divisions[li] += 1;
                if (r.time - t).abs() <= 0.002 {
                    r_same += 1;
                } else {
                    r_moved += 1;
                    moved.push((r.time - t).abs() * 1e3);
                }
            }
        }
    }

    let edges = [0.0, 5.0, 15.0, 30.0, f64::MAX];
    let moved_bins: Vec<usize> = edges
        .windows(2)
        .map(|w| moved.iter().filter(|&&m| m > w[0] && m <= w[1]).count())
        .collect();

    let downbeat_on_bar = g.downbeat.map(|d| {
        let b = truth.time_to_beat(d);
        (b / 4.0 - (b / 4.0).round()).abs() * 4.0 <= 0.1
    });

    json!({
        "song": gt["song"], "author": gt["author"], "version": gt["version"], "diff": gt["diff"],
        "audio_seconds": gt["audio_seconds"], "sample_rate": gt["sample_rate"],
        "decode_ms": gt["decode_ms"], "analyze_ms": gt["analyze_ms"], "guess_ms": guess_ms,
        "info_bpm": info_bpm, "truth_kind": truth_kind, "truth_bpm": truth_bpm,
        "game_variable": game_variable, "editor_variable": editor_variable,
        "game_bpms": game_bpms, "editor_bpms": editor_bpms, "truth_regions": truth.regions.len(),
        "notes": notes.len(), "span": [t0, t1],
        "est_bpm": g.bpm, "confidence": g.confidence, "alternatives": g.alternatives,
        "first_beat": g.first_beat, "downbeat": g.downbeat, "downbeat_on_bar": downbeat_on_bar,
        "steady": g.steady, "regions": g.regions.iter().map(|r| [r.start_time, r.start_beat, r.bpm]).collect::<Vec<_>>(),
        "ratio": g.bpm / truth_bpm,
        "phase_ms": phase_ms, "phase_share_10ms": phase_10,
        "ours_share": ours_share, "game_share": game_share, "truth_share": truth_share, "octave_share": octave_share,
        "curve_exact": curve_exact, "curve_folded": curve_folded,
        "truth_changes": truth_changes.len(), "our_changes": our_changes.len(),
        "change_recall_hits": recall_hits, "change_precision_hits": precision_hits,
        "retime_same": r_same, "retime_moved": r_moved, "retime_none": r_none,
        "retime_moved_median_ms": median(&mut moved),
        "retime_moved_bins": moved_bins,
        "retime_divisions": divisions,
    })
}

fn score(dir: &Path, corpus: &Path, out: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(corpus).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    let (mut done, mut exact) = (0, 0);
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let entry: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let hash = entry["hash"].as_str().ok_or("hash")?;
        let Some(a) = read_analysis(&dir.join(format!("{hash}.ana"))) else {
            continue;
        };
        let Ok(gt_text) = std::fs::read_to_string(dir.join(format!("{hash}.gt.json"))) else {
            continue;
        };
        let gt: Value = serde_json::from_str(&gt_text).map_err(|e| e.to_string())?;
        let mut m = metrics(&gt, &a);
        for (k, v) in entry.as_object().unwrap() {
            m[k] = v.clone();
        }
        done += 1;
        let d = (m["est_bpm"].as_f64().unwrap() - m["truth_bpm"].as_f64().unwrap()).abs();
        if d <= 0.1 && d / m["truth_bpm"].as_f64().unwrap() <= 0.005 {
            exact += 1;
        }
        lines.push(m.to_string());
    }
    std::fs::write(out, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!(
        "scored {done} maps, BPM exact {exact} ({:.1}%)",
        100.0 * exact as f64 / done.max(1) as f64
    );
    Ok(())
}
