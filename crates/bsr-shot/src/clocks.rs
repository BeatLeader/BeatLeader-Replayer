use crate::pcref::{mapped, read_json};
use serde_json::Value;
use std::path::Path;

/// WebParityProbe's freeze dumps: the cmp folder `<label>-<date>-<time>` within a few seconds of
/// the run dir `<yyyymmdd>-<hhmmss>-wp-<label>`.
pub fn probe_freezes(run_dir: &Path) -> Vec<(f64, Value)> {
    let name = run_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut parts = name.splitn(4, '-');
    let (Some(date), Some(time), Some(_), Some(label)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Vec::new();
    };
    let secs = |hms: &str| -> Option<i64> {
        let v: i64 = hms.parse().ok()?;
        Some(v / 10000 * 3600 + v / 100 % 100 * 60 + v % 100)
    };
    let Some(t0) = secs(time) else {
        return Vec::new();
    };
    let cmp = mapped(r"D:\bsq-perf\pcref\webparity\cmp");
    let Ok(dir) = std::fs::read_dir(&cmp) else {
        return Vec::new();
    };
    for e in dir.filter_map(|e| e.ok()) {
        let d = e.file_name().to_string_lossy().to_string();
        let Some(rest) = d.strip_prefix(&format!("{label}-{date}-")) else {
            continue;
        };
        if !secs(rest).is_some_and(|t| (t - t0).abs() <= 5) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(e.path().join("probe")) else {
            continue;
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
            println!("probe freezes: {d}");
            return out;
        }
    }
    Vec::new()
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
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    frames_file.map(|p| read_json(Path::new(p))).or(clock)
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
    run_dir: &Path,
    no_fixed_steps: bool,
) -> (Option<bsr_game::lights::FixedSteps>, Vec<(f32, f64)>) {
    let freezes = probe_freezes(run_dir);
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

/// Per freeze, Unity's Rigidbody interpolation factor (Time.time - Time.fixedTime) / fixedDeltaTime
/// at the crossing: after each frame's fixed loop 0 <= time - fixedTime < fixedDeltaTime, so the
/// FrameDetail frames before the crossing (their deltaTimes back from the dumped Time.time, their
/// steps from the cuts) bound fixedTime's origin; the middle of that range. TimeHelper's own factor
/// is this plus a per-session offset.
pub fn rigidbody_interpolation(clock: Option<&Value>, freezes: &[(f64, Value)]) -> Vec<(f32, f32)> {
    let Some(clock) = clock else {
        return Vec::new();
    };
    let Some(steps) = bsr_game::lights::FixedSteps::from_gameclock(clock) else {
        return Vec::new();
    };
    let fdt = f64::from(steps.dt);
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
            let u = t - steps_through(frames[k]) * fdt;
            // a resumption's hitch (a catch-up of many steps) breaks the walk
            if lo.max(u - fdt) > hi.min(u) {
                break;
            }
            lo = lo.max(u - fdt);
            hi = hi.min(u);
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
            ((time - origin - steps_through(*capture) * fdt) / fdt) as f32,
        ));
    }
    out
}

pub fn arc_run_clock(clock: &Value, run_dir: &Path) -> bsr_game::objects::arcs::RunClock {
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
        interp: probe_freezes(run_dir)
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
