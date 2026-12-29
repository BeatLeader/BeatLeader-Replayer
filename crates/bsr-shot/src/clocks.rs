use crate::pcref::read_json;
use serde_json::Value;
use std::path::Path;

/// Beat Saber's Time.maximumDeltaTime.
#[cfg_attr(not(feature = "vivify"), allow(dead_code))]
const MAX_DELTA: f32 = 0.3;

/// WebParityProbe's freeze dumps, in the pair's `probe` folder.
pub fn probe_freezes(pair_dir: &Path) -> Vec<(f64, Value)> {
    let Ok(files) = std::fs::read_dir(pair_dir.join("probe")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for f in files.filter_map(|f| f.ok()).map(|f| f.path()) {
        if !f
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("freeze-"))
            || f.extension().is_none_or(|x| x != "json")
        {
            continue;
        }
        let dump = read_json(&f);
        let Some(song) = dump["songTime"]
            .as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .or(dump["songTime"].as_f64())
        else {
            continue;
        };
        out.push((song, dump));
    }
    if !out.is_empty() {
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        println!(
            "probe freezes: {}",
            pair_dir.file_name().unwrap_or_default().to_string_lossy()
        );
    }
    out
}

/// WebParityProbe's frozen-frames.csv: each frozen frame's unscaled seconds since its freeze began.
#[cfg_attr(not(feature = "vivify"), allow(dead_code))]
pub fn frozen_holds(pair_dir: &Path) -> Vec<(u64, f32)> {
    let Ok(text) = std::fs::read_to_string(pair_dir.join("probe").join("frozen-frames.csv")) else {
        return Vec::new();
    };
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
    let col = |name: &str| header.iter().position(|h| *h == name);
    let (Some(freeze), Some(frame), Some(dt)) =
        (col("freeze"), col("frameCount"), col("unscaledDeltaTime"))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let (mut current, mut held) = (None, 0.0);
    for l in lines {
        let f: Vec<&str> = l.split(',').collect();
        let (Some(&z), Some(n), Some(d)) = (
            f.get(freeze),
            f.get(frame).and_then(|s| s.parse::<u64>().ok()),
            f.get(dt).and_then(|s| s.parse::<f64>().ok()),
        ) else {
            continue;
        };
        if current != Some(z) {
            (current, held) = (Some(z), 0.0);
        }
        held += d;
        out.push((n, held as f32));
    }
    out
}

/// The game shaders' clock (timeSinceLevelLoad + _TimeHelperOffset.y) minus the song time.
pub fn probe_clocks(freezes: &[(f64, Value)]) -> Vec<(f64, f32)> {
    let out: Vec<(f64, f32)> = freezes
        .iter()
        .filter_map(|(song, j)| {
            Some((
                *song,
                (j["clocks"]["timeSinceLevelLoad"].as_f64()?
                    + j["clocks"]["timeHelperOffset"][1].as_f64()?
                    - song) as f32,
            ))
        })
        .collect();
    if !out.is_empty() {
        println!("probe clocks: {:?}", out);
    }
    out
}

pub fn gameclock(pair: &Path, frames_file: Option<&str>) -> Option<Value> {
    let clock = std::fs::read(pair.join("gameclock.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|mut c| {
            if let Some(rows) = run_rows(pair) {
                c["runFrames"] = rows;
            }
            let pins: Vec<Value> = probe_freezes(pair)
                .iter()
                .filter_map(|(song, j)| {
                    Some(serde_json::json!([song, j["clocks"]["time"].as_f64()?]))
                })
                .collect();
            if !pins.is_empty() {
                c["freezeTimes"] = Value::Array(pins);
            }
            c
        });
    frames_file.map(|p| read_json(Path::new(p))).or(clock)
}

/// BSQBenchmark's frames.csv: [t, dt, song time] in seconds per frame that advanced the song.
fn run_rows(pair: &Path) -> Option<Value> {
    let summary = std::fs::read(pair.join("summary.json")).ok()?;
    let summary: Value = serde_json::from_slice(&summary).ok()?;
    let run_dir = crate::pcref::mapped(summary["gameRun"].as_str()?);
    let csv = std::fs::read_dir(run_dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.to_string_lossy().ends_with(".frames.csv"))?;
    let text = std::fs::read_to_string(csv).ok()?;
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next()?.split(',').collect();
    let col = |name: &str| header.iter().position(|h| *h == name);
    let (t, dt, song) = (col("t_ms")?, col("dt_ms")?, col("song_time")?);
    let rows: Vec<Value> = lines
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            let num = |c: usize| f.get(c)?.parse::<f64>().ok();
            Some(serde_json::json!([
                num(t)? / 1000.0,
                num(dt)? / 1000.0,
                num(song)?
            ]))
        })
        .collect();
    (!rows.is_empty()).then_some(Value::Array(rows))
}

fn run_rows_of(clock: Option<&Value>) -> Vec<[f64; 3]> {
    clock
        .and_then(|c| c["runFrames"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some([
                r.get(0)?.as_f64()?,
                r.get(1)?.as_f64()?,
                r.get(2)?.as_f64()?,
            ])
        })
        .collect()
}

/// Each row's index in `frames`, matched in order by song time.
fn rows_at(rows: &[[f64; 3]], frames: &[f32]) -> Vec<Option<usize>> {
    let near = |k: usize, s: f64| (f64::from(frames[k]) - s).abs() <= 6e-4;
    let mut at = vec![None; rows.len()];
    let mut from = 0;
    for (j, row) in rows.iter().enumerate() {
        let to = if from == 0 {
            frames.len()
        } else {
            (from + 64).min(frames.len())
        };
        if let Some(k) = (from..to).find(|&k| near(k, row[2])) {
            at[j] = Some(k);
            from = k + 1;
        }
    }
    at
}

/// The real seconds since the frame before each of `frames` (NaN where unrecorded), the held
/// frames and freezes included: the probe's frameClock (unscaledTime), else frames.csv's rows.
#[cfg_attr(not(feature = "vivify"), allow(dead_code))]
pub fn run_unscaled(clock: Option<&Value>, frames: &[f32]) -> Vec<f32> {
    let mut out = vec![f32::NAN; frames.len()];
    let unscaled: Vec<f64> = clock
        .and_then(|c| c["frameClock"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|r| r.get(2)?.as_f64())
        .collect();
    if unscaled.len() == frames.len() {
        for k in 1..frames.len() {
            out[k] = (unscaled[k] - unscaled[k - 1]) as f32;
        }
        return out;
    }
    let rows = run_rows_of(clock);
    let at = rows_at(&rows, frames);
    for j in 1..rows.len() {
        if let (Some(a), Some(b)) = (at[j - 1], at[j]) {
            if b == a + 1 && rows[j - 1][1] > 0.0 {
                out[b] = (rows[j - 1][1] + rows[j][0] - rows[j - 1][0] - rows[j][1]) as f32;
            }
        }
    }
    out
}

/// BSQBenchmark writes each row a frame late, its dt the mid-frame interval into that frame.
#[cfg_attr(not(feature = "vivify"), allow(dead_code))]
pub fn run_steps(clock: Option<&Value>, frames: &[f32]) -> (Vec<f32>, Vec<(usize, f32)>) {
    let mut steps = vec![f32::NAN; frames.len()];
    let mut held = Vec::new();
    let rows = run_rows_of(clock);
    if rows.len() < 2 || frames.is_empty() {
        return (steps, held);
    }
    let detail: std::collections::HashMap<u32, f64> = clock
        .and_then(|c| c["detail"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some((
                (row.get(0)?.as_f64()? as f32).to_bits(),
                row.get(1)?.as_f64()?,
            ))
        })
        .collect();
    let recorded = clock.is_some_and(|c| c["repeats"].is_array());
    let repeats = frame_repeats(clock, frames);
    let freezes = clock_freezes(clock);
    let near = |k: usize, s: f64| (f64::from(frames[k]) - s).abs() <= 6e-4;
    let at = rows_at(&rows, frames);
    for j in 0..rows.len() - 1 {
        let (Some(a), Some(b)) = (at[j], at[j + 1]) else {
            continue;
        };
        let into = rows[j][1];
        if b != a + 1 || into <= 0.0 || freezes.iter().any(|&z| near(a, f64::from(z))) {
            continue;
        }
        let gap = rows[j + 1][0] - rows[j][0] - rows[j + 1][1];
        if gap < 5e-4 {
            steps[b] = into as f32;
        } else if recorded {
            let reps: f64 = repeats
                .iter()
                .filter(|r| r.0 == a)
                .map(|r| f64::from(r.1))
                .sum();
            steps[b] = (into + gap - reps) as f32;
        } else if let Some(own) = detail.get(&frames[b].to_bits()) {
            held.push((a, (into + gap - own) as f32));
        } else {
            held.push((a, into as f32));
            steps[b] = gap as f32;
        }
    }
    (steps, held)
}

/// Unity clamps each frame's deltaTime to maximumDeltaTime, so a hitch loses Time.time against frames.csv.
#[cfg_attr(not(feature = "vivify"), allow(dead_code))]
pub fn clamp_losses(
    clock: Option<&Value>,
    times: &[f32],
    delta_times: &mut [f32],
    recorded: &[bool],
    repeats: &[(usize, f32)],
) -> Vec<String> {
    let pins: Vec<(f64, f64)> = clock
        .and_then(|c| c["freezeTimes"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|r| Some((r.get(0)?.as_f64()?, r.get(1)?.as_f64()?)))
        .collect();
    let mut notes = Vec::new();
    for w in pins.windows(2) {
        let ((s0, t0), (s1, t1)) = (w[0], w[1]);
        let k = times.partition_point(|&x| f64::from(x) <= s0 + 1e-4);
        let end = times.partition_point(|&x| f64::from(x) <= s1 + 1e-4);
        if k == 0 || end <= k {
            continue;
        }
        let mut run: f64 = (k..end)
            .map(|j| {
                let d = delta_times[j];
                f64::from(if d.is_finite() && d > 0.0 {
                    d
                } else {
                    (times[j] - times[j - 1]).min(MAX_DELTA)
                })
            })
            .sum();
        run += repeats
            .iter()
            .filter(|r| r.0 + 1 >= k && r.0 + 1 < end)
            .map(|r| f64::from(r.1))
            .sum::<f64>();
        let loss = run - (t1 - t0);
        let long: Vec<usize> = (k..end)
            .filter(|&j| recorded.get(j) == Some(&true) && delta_times[j] > MAX_DELTA)
            .collect();
        let excess: f64 = long
            .iter()
            .map(|&j| f64::from(delta_times[j] - MAX_DELTA))
            .sum();
        if loss <= 0.0 || excess <= 0.0 {
            continue;
        }
        let f = (loss / excess).min(1.0);
        for &j in &long {
            delta_times[j] -= (f * f64::from(delta_times[j] - MAX_DELTA)) as f32;
        }
        notes.push(format!(
            "{s0:.3} - {s1:.3} s: {:.4} s of the {excess:.4} s over 0.3 s in {} frames.csv steps",
            f * excess,
            long.len()
        ));
    }
    notes
}

pub fn frame_times(gameclock: Option<&Value>) -> Vec<f32> {
    gameclock
        .and_then(|c| c["frames"].as_array())
        .map_or(Vec::new(), |a| {
            a.iter()
                .filter_map(|x| x.as_f64())
                .map(|x| x as f32)
                .collect()
        })
}

/// bsipa.log: "freeze step: crossing <T> at song time <S> (delta <D> -> <d>)"
pub fn crossing_dts(run_dir: &Path) -> Vec<(f64, f32)> {
    std::fs::read(run_dir.join("bsipa.log"))
        .map(|b| {
            String::from_utf8_lossy(&b)
                .lines()
                .filter_map(|l| {
                    let rest =
                        &l[l.find("freeze step: crossing ")? + "freeze step: crossing ".len()..];
                    let at: f64 = rest.split_whitespace().next()?.parse().ok()?;
                    let delta = &rest[rest.find("(delta ")? + "(delta ".len()..];
                    Some((at, delta.split_whitespace().next()?.parse().ok()?))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn frame_dts(clock: Option<&Value>, frames: &[f32], crossings: &[(f64, f32)]) -> Vec<f32> {
    let detail: std::collections::HashMap<u32, f32> = clock
        .and_then(|c| c["detail"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some((
                (row.get(0)?.as_f64()? as f32).to_bits(),
                row.get(1)?.as_f64()? as f32,
            ))
        })
        .collect();
    frames
        .iter()
        .map(|&t| {
            detail
                .get(&t.to_bits())
                .copied()
                .or_else(|| {
                    crossings
                        .iter()
                        .find(|c| (c.0 - f64::from(t)).abs() < 1e-4)
                        .map(|c| c.1)
                })
                .unwrap_or(f32::NAN)
        })
        .collect()
}

/// The probe's `repeats` rows `[song time, deltaTime, frame]` (frames that held the song time) as
/// (the index in `frames` of the frame they follow, deltaTime), ascending.
pub fn frame_repeats(clock: Option<&Value>, frames: &[f32]) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = clock
        .and_then(|c| c["repeats"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let song = row.get(0)?.as_f64()? as f32;
            let dt = row.get(1)?.as_f64()? as f32;
            let k = frames.partition_point(|&t| t < song);
            (frames.get(k)?.to_bits() == song.to_bits()).then_some((k, dt))
        })
        .collect();
    out.sort_by_key(|r| r.0);
    out
}

pub fn clock_freezes(clock: Option<&Value>) -> Vec<f32> {
    clock
        .and_then(|c| c["freezes"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|f| {
            f["songTime"]
                .as_str()
                .and_then(|s| s.parse::<f32>().ok())
                .or_else(|| f["songTime"].as_f64().map(|x| x as f32))
        })
        .collect()
}

pub fn lights_pcref_clocks(
    clock: Option<&Value>,
    pair_dir: &Path,
    no_fixed_steps: bool,
) -> (Option<bsr_game::lights::FixedSteps>, Vec<(f32, f64)>) {
    let freezes = probe_freezes(pair_dir);
    let time_helper = freezes
        .iter()
        .filter_map(|(t, v)| Some((*t as f32, v["timeHelper"][0]["time"].as_f64()?)))
        .collect();
    let steps = clock
        .filter(|_| !no_fixed_steps)
        .and_then(bsr_game::lights::FixedSteps::from_gameclock)
        .map(|mut s| {
            s.interp = freezes
                .iter()
                .filter_map(|(t, v)| {
                    Some((
                        *t as f32,
                        v["timeHelper"][0]["interpolationFactor"].as_f64()? as f32,
                    ))
                })
                .collect();
            s
        });
    (steps, time_helper)
}

/// Per freeze, Unity's Rigidbody interpolation factor (Time.time - fixedTime) / fixedDeltaTime.
pub fn rigidbody_interpolation(clock: Option<&Value>, freezes: &[(f64, Value)]) -> Vec<(f32, f32)> {
    let Some(clock) = clock else {
        return Vec::new();
    };
    let Some(steps) = bsr_game::lights::FixedSteps::from_gameclock(clock) else {
        return Vec::new();
    };
    let fixed_dt = f64::from(steps.dt);
    let steps_through = |song: f64| steps.cuts.partition_point(|&c| c < song as f32) as f64;
    let detail: std::collections::HashMap<u64, f64> = clock["detail"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| Some((row.get(0)?.as_f64()?.to_bits(), row.get(1)?.as_f64()?)))
        .collect();
    let frames: Vec<f64> = clock["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect();
    let mut out = Vec::new();
    let mut since = f64::NEG_INFINITY;
    for (capture, dump) in freezes {
        // from 0.1 s after the previous freeze: the resumption's steps keep the frozen song time
        let after = since + 0.1;
        since = *capture;
        let Some(time) = dump["clocks"]["time"].as_f64() else {
            continue;
        };
        let Some(mut k) = (0..frames.len()).min_by(|&a, &b| {
            (frames[a] - capture)
                .abs()
                .total_cmp(&(frames[b] - capture).abs())
        }) else {
            continue;
        };
        let (mut lo, mut hi, mut t, mut used) = (f64::NEG_INFINITY, f64::INFINITY, time, 0);
        while let Some(&dt) = detail
            .get(&frames[k].to_bits())
            .filter(|_| frames[k] > after)
        {
            // after a frame's fixed loop 0 <= Time.time - fixedTime < fixedDeltaTime
            let unstepped = t - steps_through(frames[k]) * fixed_dt;
            // a resumption's hitch (a catch-up of many steps) breaks the walk
            if lo.max(unstepped - fixed_dt) > hi.min(unstepped) {
                break;
            }
            lo = lo.max(unstepped - fixed_dt);
            hi = hi.min(unstepped);
            t -= dt;
            used += 1;
            if k == 0 {
                break;
            }
            k -= 1;
        }
        if used == 0 {
            continue;
        }
        let origin = (lo + hi) * 0.5;
        out.push((
            *capture as f32,
            ((time - origin - steps_through(*capture) * fixed_dt) / fixed_dt) as f32,
        ));
    }
    out
}

pub fn arc_run_clock(clock: &Value, pair_dir: &Path) -> bsr_game::objects::arcs::RunClock {
    let num = |v: &Value| {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    };
    let mut frames: Vec<f32> = clock["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_f64())
        .map(|x| x as f32)
        .collect();
    frames.sort_by(f32::total_cmp);
    bsr_game::objects::arcs::RunClock {
        cuts: clock["cuts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| x.as_f64().map_or(f32::NEG_INFINITY, |v| v as f32))
            .collect(),
        frames,
        steps: clock["freezes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| Some((num(&f["songTime"])? as f32, f["steps"].as_u64()? as usize)))
            .collect(),
        interp: probe_freezes(pair_dir)
            .iter()
            .filter_map(|(t, v)| {
                Some((
                    *t as f32,
                    v["timeHelper"][0]["interpolationFactor"].as_f64()? as f32,
                ))
            })
            .collect(),
    }
}

/// f64: the particle anchors place emissions within a frame's microseconds.
pub fn particle_frame_times(clock: Option<&Value>) -> bsr_particles::FrameTimes {
    let frames64: Vec<f64> = clock
        .and_then(|c| c["frames"].as_array())
        .map_or(Vec::new(), |a| {
            a.iter().filter_map(|x| x.as_f64()).collect()
        });
    let mut detail_dts = std::collections::HashMap::new();
    for row in clock
        .and_then(|c| c["detail"].as_array())
        .into_iter()
        .flatten()
    {
        if let (Some(t), Some(dt)) = (
            row.get(0).and_then(Value::as_f64),
            row.get(1).and_then(Value::as_f64),
        ) {
            detail_dts.insert((t as f32).to_bits(), dt);
        }
    }
    bsr_particles::FrameTimes {
        times: frames64.clone(),
        delta_times: frames64
            .iter()
            .map(|t| {
                detail_dts
                    .get(&(*t as f32).to_bits())
                    .copied()
                    .unwrap_or(f64::NAN)
            })
            .collect(),
        freeze_time: None,
    }
}

pub fn run_dts(run_dir: &Path) -> Vec<(f32, f32)> {
    std::fs::read_dir(run_dir)
        .ok()
        .and_then(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.path())
                .find(|p| p.to_string_lossy().ends_with(".frames.csv"))
        })
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| {
            let mut lines = text.lines();
            let header: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
            let (Some(dt_col), Some(t_col)) = (
                header.iter().position(|h| *h == "dt_ms"),
                header.iter().position(|h| *h == "song_time"),
            ) else {
                return Vec::new();
            };
            lines
                .filter_map(|l| {
                    let f: Vec<&str> = l.split(',').collect();
                    Some((
                        f.get(t_col)?.parse().ok()?,
                        f.get(dt_col)?.parse::<f32>().ok()? / 1000.0,
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{clamp_losses, run_steps, run_unscaled};
    use serde_json::{json, Value};

    const FRAMES: [f32; 8] = [
        10.0, 10.0167, 10.0333, 10.3, 10.3167, 10.3333, 10.6, 10.6167,
    ];

    fn clock(extra: Value) -> Value {
        let mut c = json!({
            "frames": FRAMES,
            "freezes": [{"songTime": "10.333"}],
            "runFrames": [
                [1.0, 0.0167, 10.0],
                [1.0167, 0.0166, 10.017],
                [1.2867, 0.27, 10.033],
                [1.5534, 0.0167, 10.3],
                [1.57, 0.0166, 10.317],
                [1.77, 0.2, 10.333],
                [6.7867, 0.0167, 10.6],
                [6.8034, 0.0167, 10.617],
            ],
        });
        for (k, v) in extra.as_object().unwrap() {
            c[k] = v.clone();
        }
        c
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn run_steps_from_the_frames_csv() {
        let c = clock(json!({}));
        let (steps, held) = run_steps(Some(&c), &FRAMES);
        let want = [
            f32::NAN,
            0.0167,
            0.0166,
            0.25,
            0.0167,
            0.0166,
            f32::NAN,
            0.0167,
        ];
        assert!(
            steps
                .iter()
                .zip(want)
                .all(|(&s, w)| (s.is_nan() && w.is_nan()) || close(s, w)),
            "{steps:?}"
        );
        assert_eq!(held.len(), 1, "{held:?}");
        assert!(held[0].0 == 2 && close(held[0].1, 0.27), "{held:?}");

        let c = clock(json!({"detail": [[10.3, 0.24]]}));
        let (_, held) = run_steps(Some(&c), &FRAMES);
        assert!(
            held[0].0 == 2 && close(held[0].1, 0.27 + 0.25 - 0.24),
            "{held:?}"
        );

        let c = clock(json!({"repeats": [[10.0333, 0.27, 99]]}));
        let (steps, held) = run_steps(Some(&c), &FRAMES);
        assert!(held.is_empty(), "{held:?}");
        assert!(close(steps[3], 0.25), "{steps:?}");

        let (steps, held) = run_steps(Some(&json!({"frames": FRAMES})), &FRAMES);
        assert!(steps.iter().all(|s| s.is_nan()) && held.is_empty());

        let mut c = clock(json!({}));
        c["runFrames"][0] = json!([0.0, 0.0, 10.0]);
        let (steps, held) = run_steps(Some(&c), &FRAMES);
        assert!(steps[1].is_nan() && held.len() == 1, "{steps:?} {held:?}");
    }

    #[test]
    fn unscaled_steps_hold_the_freezes() {
        let c = clock(json!({}));
        let real = run_unscaled(Some(&c), &FRAMES);
        let want = [f32::NAN, 0.0168, 0.0166, 0.52, 0.0167, 0.0166, 5.2, 0.0167];
        assert!(
            real.iter()
                .zip(want)
                .all(|(&s, w)| (s.is_nan() && w.is_nan()) || close(s, w)),
            "{real:?}"
        );
        let mut c = clock(json!({}));
        c["runFrames"][0] = json!([0.0, 0.0, 10.0]);
        assert!(run_unscaled(Some(&c), &FRAMES)[1].is_nan());
        let mut c = clock(json!({}));
        c["frameClock"] = json!(FRAMES
            .iter()
            .enumerate()
            .map(|(k, &t)| json!([t, 0.0, 40.0 + k as f64 * 0.5, k]))
            .collect::<Vec<_>>());
        let real = run_unscaled(Some(&c), &FRAMES);
        assert!(
            real[0].is_nan() && real[1..].iter().all(|&s| close(s, 0.5)),
            "{real:?}"
        );
    }

    #[test]
    fn clamp_losses_come_off_the_long_steps() {
        let times = [10.0, 10.0167, 10.5, 10.5167, 11.3, 11.3167, 12.0];
        let base = [f32::NAN, 0.0167, 0.5, 0.0167, 0.8, 0.0167, 0.0167];
        let recorded = [false, true, true, true, true, true, false];
        let run = 0.0167 * 4.0 + 0.5 + 0.8 + 0.27 + 0.3;
        let pinned = |loss: f64| {
            let c = json!({"freezeTimes": [[10.0, 50.0], [12.0, 50.0 + run - loss]]});
            let mut d = base;
            let notes = clamp_losses(Some(&c), &times, &mut d, &recorded, &[(0, 0.3), (5, 0.27)]);
            (d, notes)
        };
        let (d, notes) = pinned(0.35);
        assert!(close(d[2], 0.4) && close(d[4], 0.55), "{d:?}");
        assert!(
            close(d[1], 0.0167) && close(d[6], 0.0167) && notes.len() == 1,
            "{d:?}"
        );
        let (d, _) = pinned(0.9);
        assert!(close(d[2], 0.3) && close(d[4], 0.3), "{d:?}");
        let (d, notes) = pinned(-0.05);
        assert!(
            close(d[2], 0.5) && close(d[4], 0.8) && notes.is_empty(),
            "{d:?}"
        );
    }
}
