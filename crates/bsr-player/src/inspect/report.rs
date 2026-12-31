use bsr_format::bsor::NoteEventType;
use bsr_game::inspect::{flags, BladeCheck, CutCheck, CutReport, NoteTurn};
use bsr_game::replay::ReplayTrack;
use bsr_game::{GameplayType, Level};
use glam::Vec3;
use serde_json::{json, Value};

use super::{blade_tip, millimetres, Body, Ghost};

fn rounded(v: f32, scale: f64) -> Value {
    if v.is_finite() {
        json!((v as f64 * scale).round() / scale)
    } else {
        Value::Null
    }
}

fn metres(v: Vec3) -> Value {
    json!(v.to_array().map(|c| rounded(c, 10_000.0)))
}

pub(super) fn cuts_json(level: &Level, report: &CutReport) -> Value {
    let rules = &report.rules;
    let placement = &report.placement;
    let count = |flag: u32| {
        report
            .cuts
            .iter()
            .filter(|cut| cut.flags & flag != 0)
            .count()
    };
    let cuts: Vec<Value> = report.cuts.iter().map(|cut| cut_json(level, cut)).collect();
    json!({
        "rules": {
            "proMode": rules.boxes.pro_mode, "oldDots": rules.boxes.old_dots, "directionTolerance": rules.direction_tolerance,
            "hitboxLimit": millimetres(rules.hitbox_limit), "minSpeed": rules.min_speed,
        },
        "placement": {
            "heightShift": millimetres(placement.height_shift), "turnSpread": rounded(placement.turn_spread, 100.0),
            "contradicted": placement.contradicted,
            "turn": match placement.turn {
                NoteTurn::Head => "head",
                NoteTurn::Own => "own",
                NoteTurn::Upright => "upright",
            },
        },
        "measured": report.measured, "otherSabers": report.other_sabers, "otherPlaces": report.other_places,
        "counts": {
            "outside": count(flags::OUTSIDE), "direction": count(flags::DIRECTION), "slow": count(flags::SLOW),
            "saber": count(flags::SABER), "unmatched": count(flags::UNMATCHED),
        },
        "cuts": cuts,
    })
}

fn cut_json(level: &Level, check: &CutCheck) -> Value {
    let note = check.note.map(|index| {
        let note = &level.notes[index as usize];
        json!({
            "time": rounded(note.time, 10_000.0), "line": note.line_index, "layer": note.line_layer, "color": note.color as i32, "direction": note.cut_direction,
            "kind": match note.gameplay {
                GameplayType::Normal => "note",
                GameplayType::Bomb => "bomb",
                GameplayType::BurstSliderHead => "chain",
                GameplayType::BurstSliderElement => "link",
            },
        })
    });
    let recorded = check.cut.map(|cut| {
        json!({
            "speed": rounded(cut.saber_speed, 100.0), "distance": millimetres(cut.cut_distance_to_center), "deviation": rounded(cut.cut_dir_deviation, 10.0),
            "timing": rounded(cut.time_deviation, 10_000.0), "before": rounded(cut.before_cut_rating, 1000.0), "after": rounded(cut.after_cut_rating, 1000.0),
            "speedOk": cut.speed_ok, "directionOk": cut.direction_ok, "saberOk": cut.saber_type_ok,
        })
    });
    json!({
        "event": check.event, "time": rounded(check.time, 10_000.0), "hand": check.hand, "flags": flag_names(check.flags), "note": note, "cut": recorded,
        "kind": match check.kind {
            NoteEventType::Good => "good",
            NoteEventType::Bad => "bad",
            NoteEventType::Miss => "miss",
            NoteEventType::Bomb => "bomb",
            _ => "unknown",
        },
        "at": check.place.map(|place| metres(place.w_axis.truncate())),
        "blade": check.blade.as_ref().map(blade_json),
    })
}

fn flag_names(bits: u32) -> Vec<&'static str> {
    [
        (flags::OUTSIDE, "outside"),
        (flags::DIRECTION, "direction"),
        (flags::SLOW, "slow"),
        (flags::SABER, "saber"),
        (flags::UNMATCHED, "unmatched"),
    ]
    .into_iter()
    .filter(|(flag, _)| bits & flag != 0)
    .map(|(_, name)| name)
    .collect()
}

fn blade_json(blade: &BladeCheck) -> Value {
    json!({
        "time": rounded(blade.time, 100_000.0), "gap": millimetres(blade.gap), "limit": millimetres(blade.limit), "scale": rounded(blade.scale, 1000.0),
        "direction": blade.direction.map(|angle| rounded(angle, 10.0)), "placeError": blade.place_error.map(millimetres),
        "turnError": blade.turn_error.map(|angle| rounded(angle, 100.0)), "onBlade": metres(blade.on_blade), "onBox": metres(blade.on_box),
    })
}

/// [tips, head]: the metres between the same points of two bodies.
fn apart(a: &Body, b: &Body) -> [f32; 3] {
    let tip = |hand: usize| blade_tip(a.hands[hand]).distance(blade_tip(b.hands[hand]));
    [tip(0), tip(1), a.head.position.distance(b.head.position)]
}

pub(super) fn distances(
    track: &ReplayTrack,
    other: &ReplayTrack,
    offset: f32,
    parts: usize,
) -> Vec<f32> {
    let (Some(&first), Some(&last)) = (track.times.first(), track.times.last()) else {
        return Vec::new();
    };
    let (Some(&from), Some(&to)) = (other.times.first(), other.times.last()) else {
        return Vec::new();
    };
    let length = (last - first).max(1e-3);
    let mut largest: Vec<Option<(f32, [f32; 3])>> = vec![None; parts];
    for &time in &track.times {
        let there = time + offset;
        if there < from || there > to {
            continue;
        }
        let (Some(a), Some(b)) = (Body::at(track, time), Body::at(other, there)) else {
            continue;
        };
        let part = (((time - first) / length * parts as f32) as usize).min(parts - 1);
        let distances = apart(&a, &b);
        let furthest = |distances: &[f32; 3]| distances.iter().copied().fold(0.0, f32::max);
        let (at, known) = largest[part].get_or_insert((time, [0.0; 3]));
        if furthest(&distances) > furthest(known) {
            *at = time;
        }
        for (known, distance) in known.iter_mut().zip(distances) {
            *known = known.max(distance);
        }
    }
    largest
        .into_iter()
        .flatten()
        .flat_map(|(at, distances)| {
            let [left, right, head] = distances.map(|v| v * 1000.0);
            [at, left, right, head]
        })
        .collect()
}

pub(super) fn motion_json(track: &ReplayTrack, time: f32, ghosts: &[Ghost]) -> Value {
    let Some(body) = Body::at(track, time) else {
        return Value::Null;
    };
    let frame = track.frame_index(time);
    let before = frame.checked_sub(1).map(|k| track.times[k]);
    let gap = before.map(|before| (track.times[frame] - before) / track.time_scale.max(1e-3));
    let earlier = before.and_then(|before| Body::at(track, before));
    let now = Body::at(track, track.times[frame]);
    let hands: Vec<Value> = (0..2)
        .map(|hand| {
            let pose = body.hands[hand];
            let speed = match (earlier, now, gap) {
                (Some(a), Some(b), Some(gap)) if gap > 1e-5 => {
                    let turn = a.hands[hand]
                        .rotation
                        .normalize()
                        .angle_between(b.hands[hand].rotation.normalize());
                    let moved = blade_tip(a.hands[hand]).distance(blade_tip(b.hands[hand]));
                    Some((moved / gap, turn.to_degrees() / gap))
                }
                _ => None,
            };
            json!({
                "hilt": metres(pose.position), "tip": metres(blade_tip(pose)),
                "speed": speed.map(|(speed, _)| rounded(speed, 100.0)), "turn": speed.map(|(_, turn)| rounded(turn, 1.0)),
            })
        })
        .collect();
    let ghosts: Vec<Value> = ghosts
        .iter()
        .map(|ghost| {
            let Some(other) = Body::at(&ghost.track, time + ghost.offset) else {
                return Value::Null;
            };
            let [left, right, head] = apart(&body, &other);
            let hilt = |hand: usize| {
                body.hands[hand]
                    .position
                    .distance(other.hands[hand].position)
            };
            let angle = |hand: usize| {
                let blade = |b: &Body| b.hands[hand].rotation.normalize() * Vec3::Z;
                rounded(blade(&body).angle_between(blade(&other)).to_degrees(), 100.0)
            };
            json!({
                "tips": [millimetres(left), millimetres(right)], "hilts": [millimetres(hilt(0)), millimetres(hilt(1))],
                "head": millimetres(head), "angles": [angle(0), angle(1)],
            })
        })
        .collect();
    json!({
        "time": rounded(time, 100_000.0), "frame": frame, "frames": track.times.len(), "frameTime": rounded(track.times[frame], 100_000.0),
        "gap": gap.map(|gap| rounded(gap, 100_000.0)), "head": metres(body.head.position), "hands": hands, "ghosts": ghosts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_format::bsor::{Frame, Replay};

    fn track(lift: f32) -> ReplayTrack {
        let mut replay = Replay::default();
        replay.frames = (0..200)
            .map(|i| {
                let mut frame = Frame {
                    time: i as f32 * 0.01,
                    ..Default::default()
                };
                for pose in [&mut frame.head, &mut frame.left, &mut frame.right] {
                    pose.rotation.w = 1.0;
                }
                frame.left.position.x = i as f32 * 0.01;
                frame.right.position.y = if i >= 100 { lift } else { 0.0 };
                frame
            })
            .collect();
        ReplayTrack::new(&replay)
    }

    #[test]
    fn distances_keep_the_largest_of_each_part() {
        let parts = distances(&track(0.0), &track(0.05), 0.0, 4);
        assert_eq!(parts.len(), 4 * 4);
        let right: Vec<f32> = parts.chunks(4).map(|part| part[2].round()).collect();
        assert_eq!(right, [0.0, 0.0, 50.0, 50.0]);
        assert!(parts.chunks(4).all(|part| part[1] == 0.0 && part[3] == 0.0));
        let late = distances(&track(0.0), &track(0.0), 1.0, 2);
        assert_eq!(late.len(), 4);
        assert!((late[1] - 1000.0).abs() < 1.0);
    }

    #[test]
    fn motion_gives_speeds_and_the_way_to_the_others() {
        let ghosts = [Ghost {
            track: track(0.05),
            color: [1.0; 3],
            offset: 0.0,
            shown: true,
        }];
        let motion = motion_json(&track(0.0), 1.5, &ghosts);
        assert_eq!(motion["frame"], 150);
        assert_eq!(motion["hands"][0]["speed"], 1.0);
        assert_eq!(motion["ghosts"][0]["tips"], json!([0.0, 50.0]));
        assert_eq!(motion["ghosts"][0]["angles"], json!([0.0, 0.0]));
    }
}
