//! Mapping Extensions (github.com/Kylemc1413/MappingExtensions, release 1.7.6 for game 1.40.x: the mod the 1.40.8
//! replays ran; MIT, ported with attribution): precision and extended lanes / layers, 360-degree cut directions,
//! precise wall sizes and the v2 wall type encodings, its mirror rules and its 360-map rotation values.
//!
//! Gates ([`Me`]): `installed` (a requirement starting with "Mapping Extensions": SongCore only plays maps whose
//! requirements are registered) applies the unconditional patches: converters, mirror, 360-map rotation values. A map
//! requiring nothing of the mod keeps the base game's conversions. `active` ("Mapping Extensions" itself required)
//! also applies the spawn geometry and the precise angles.
//!
//! The beatmap is processed in the menu, where the mod is inactive: BeatmapObjectsInTimeRowProcessor snaps with the
//! 1.40 game's Get2DNoteOffset ([`processor_note_offset`]), grouping columns by the exact line index.
//!
//! A precise index `i` (|i| >= 1000) is lane `i / 1000 - 1` (`i <= -1000`: `(i + 2000) / 1000 - 1`), layers the same;
//! values between -1000 and 1000 outside 0..=3 / 0..=2 are extended lanes / layers.
//!
//! Not ported: GetBasicCutInfo (2000..=2360 cut as Any): the replays carry each cut's result. Noodle maps keep
//! Noodle's own spawn geometry.

use bsr_format::beatmap::{convert, MapVersion};
use glam::{Vec2, Vec3};

use crate::movement;
use crate::timerow::{cut_direction_angle, cut_direction_vector, CUT_ANY};
use crate::umath::{d, euler_deg, st};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Me {
    pub installed: bool,
    /// Plugin.active.
    pub active: bool,
}

impl Me {
    pub fn of(requirements: &[String]) -> Me {
        Me {
            installed: requirements.iter().any(|r| r.starts_with("Mapping Extensions")),
            active: requirements.iter().any(|r| r == "Mapping Extensions"),
        }
    }
}

/// A precision lane, layer or wall size.
#[inline]
pub fn precise(value: i32) -> bool {
    value >= 1000 || value <= -1000
}

/// A 360-degree cut direction: 1000..=1360 (arrow) or 2000..=2360 (dot).
#[inline]
pub fn precise_cut(dir: i32) -> bool {
    (1000..=1360).contains(&dir) || (2000..=2360).contains(&dir)
}

// Converters (installed).

/// ConvertNoteLineLayer + the mod's postfix: layers above 2 or below 0 are kept.
pub fn note_line_layer(me: Me, layer: i32) -> i32 {
    if me.installed && !(0..=2).contains(&layer) {
        layer
    } else {
        convert::note_line_layer(layer)
    }
}

/// A v3 / v4 wall's layer: v3 keeps layers above 2 (negative ones are Base); the 1.40 v4 loader converts wall layers
/// like note layers. v2 layers come from the type ([`v2_obstacle`]).
pub fn obstacle_line_layer(me: Me, version: MapVersion, layer: i32) -> i32 {
    match version {
        MapVersion::V3 if me.installed && layer > 2 => layer,
        MapVersion::V4 if me.installed => note_line_layer(me, layer),
        _ => convert::obstacle_line_layer(version, layer),
    }
}

/// The v2 wall types the mod decodes: 1000..=4000 = height `type - 1000` (thousandths of a full wall's 5 layers) from
/// the floor; 4001..=4005000 = `height · 1000 + start + 4001` (a start of 750 is 5 layers up). Returns a precision
/// (layer, height); None: a base type.
pub fn v2_obstacle(me: Me, kind: i32) -> Option<(i32, i32)> {
    if !me.installed || !(1000..=4005000).contains(&kind) {
        return None;
    }
    let (obs_height, start_height) = if kind >= 4001 {
        let t = kind - 4001;
        (t / 1000, t % 1000)
    } else {
        (kind - 1000, 0)
    };
    let height = (obs_height as f64 / 1000.0 * 5.0 * 1000.0 + 1000.0) as i32;
    let layer = (start_height as f64 / 750.0 * 5.0 * 1000.0 + 1334.0) as i32;
    Some((layer, height))
}

/// ConvertNoteCutDirection + the mod's postfix: 1000..=1360 / 2000..=2360 are kept.
pub fn cut_direction(me: Me, dir: i32) -> i32 {
    if me.installed && precise_cut(dir) {
        dir
    } else {
        convert::cut_direction(dir)
    }
}

/// SpawnRotationForEventValue + the mod's postfix (360 maps): v2 event values 1000..=1720 are `value - 1360` degrees.
pub fn v2_spawn_rotation(me: Me, value: i32) -> i32 {
    if me.installed && (1000..=1720).contains(&value) {
        value - 1360
    } else {
        convert::v2_spawn_rotation(value)
    }
}

// Mirror (installed).

/// NoteData / SliderData.Mirror line index: precise lanes mirror around the centre (re-encoded on the negative side
/// from 4000 up); every other value as the base game.
pub fn mirror_line_index(me: Me, index: i32) -> i32 {
    if me.installed && precise(index) {
        let mut i = if index <= -1000 { index + 2000 } else { index };
        let left = i >= 4000;
        i = 5000 - i;
        if left {
            i -= 2000;
        }
        i
    } else {
        4 - 1 - index
    }
}

/// ObstacleData.Mirror's line index: the base `4 - width - i` unless the lane or the width is precise or the lane is
/// extended; precise walls mirror their span around lane 2 in thousandths and re-encode it.
pub fn mirror_obstacle_line_index(me: Me, index: i32, width: i32) -> i32 {
    let precise_width = precise(width);
    if !me.installed || ((0..=3).contains(&index) && !precise_width) {
        return 4 - width - index;
    }
    if precise(index) || precise_width {
        let mut l = if index <= -1000 {
            index + 1000
        } else if index >= 1000 {
            index - 1000
        } else {
            index * 1000
        };
        l = (l - 2000) * -1 + 2000;
        let w = if !precise_width {
            width * 1000
        } else if width >= 1000 {
            width - 1000
        } else {
            width + 1000
        };
        l -= w;
        if l < 0 {
            l - 1000
        } else {
            l + 1000
        }
    } else {
        let mirror_lane = (index - 2) * -1 + 2;
        mirror_lane - width
    }
}

/// NoteCutDirectionExtensions.Mirrored + the mod's postfix; None for the base directions.
pub fn mirrored_precise_cut(dir: i32) -> Option<i32> {
    if (1000..=1360).contains(&dir) {
        Some(2360 - dir)
    } else if (2000..=2360).contains(&dir) {
        Some(4360 - dir)
    } else {
        None
    }
}

// Spawn geometry (active).

/// GetNoteOffset / GetObstacleOffset x: a precise lane is `-1.5 + i * 0.6 / 1000` (no further × 0.6).
pub fn line_x(me: Me, index: i32) -> f32 {
    if me.active && precise(index) {
        let i = if index <= -1000 { index + 2000 } else { index };
        let num = st(-(4.0 - 1.0) * 0.5);
        st(d(num) + i as f64 * d(movement::NOTE_LINES_DISTANCE) / 1000.0)
    } else {
        movement::line_x(index)
    }
}

/// LineYPosForLineLayer + the mod's postfix; extended layers continue linearly (as the 1.44 game does).
pub fn line_y(me: Me, layer: i32) -> f32 {
    const UPPER: f32 = 0.85;
    const DELTA: f32 = 0.6;
    if me.active && precise(layer) {
        st(d(UPPER) - d(DELTA) - d(DELTA) + layer as f64 * d(DELTA) / 1000.0)
    } else if me.active && !(0..=2).contains(&layer) {
        st(d(UPPER) - d(DELTA) + layer as f64 * d(DELTA))
    } else {
        movement::line_y(layer)
    }
}

/// HighestJumpPosYForLineLayer (with the jump offset) + the mod's postfix.
pub fn highest_jump_y(me: Me, layer: i32, jump_offset_y: f32) -> f32 {
    const UPPER: f32 = 1.4;
    let delta = st(d(1.9f32) - d(UPPER));
    if me.active && precise(layer) {
        st(d(UPPER) - d(delta) - d(delta) + d(jump_offset_y) + layer as f64 * d(delta) / 1000.0)
    } else if me.active && !(0..=2).contains(&layer) {
        st(d(UPPER) - d(delta) + d(jump_offset_y) + layer as f64 * d(delta))
    } else {
        st(d(movement::highest_jump_y(layer)) + d(jump_offset_y))
    }
}

/// GetGravityBase.
pub fn gravity_base(me: Me, layer: i32, before_jump_layer: i32, jump_offset_y: f32) -> f32 {
    if !me.active {
        return movement::gravity_base(layer, before_jump_layer, jump_offset_y);
    }
    st(d(highest_jump_y(me, layer, jump_offset_y)) - d(line_y(me, before_jump_layer)))
}

/// GetNoteOffset (right vector +x).
pub fn note_offset(me: Me, index: i32, layer: i32) -> Vec3 {
    if !me.active {
        return movement::note_offset(index, layer);
    }
    Vec3::new(line_x(me, index), line_y(me, layer), 0.0)
}

/// GetObstacleSpawnData's width in lanes through the mod's transpiler: a precise width is `(w - 1000) / 1000`.
pub fn obstacle_width_lanes(me: Me, width: i32) -> f32 {
    let w = width as f32;
    if !me.active || (w < 1000.0 && w > -1000.0) {
        return w;
    }
    let w = if w <= -1000.0 { st(d(w) + 2000.0) } else { w };
    st((d(w) - 1000.0) / 1000.0)
}

/// ObstacleController.Init's prefix: the wall height in metres (`spawn_height`: the base, capped one). Heights 3..=999
/// are uncapped. Mod bug not ported: 1.7.6 multiplies the base height of -999..=2 by 0.6 a second time.
pub fn obstacle_height(me: Me, height: i32, spawn_height: f32) -> f32 {
    if !me.active {
        return spawn_height;
    }
    let h = height as f32;
    let layers = if h <= -1000.0 {
        st((d(h) + 2000.0) / 1000.0)
    } else if h >= 1000.0 {
        st((d(h) - 1000.0) / 1000.0)
    } else if h > 2.0 {
        h
    } else {
        return spawn_height;
    };
    st(d(layers) * 0.6f32 as f64)
}

// Cut directions (active).

/// NoteCutDirectionExtensions.RotationAngle + the mod's postfix (0 = down, 90 = left).
pub fn rotation_angle(me: Me, dir: i32) -> f32 {
    if me.active {
        if (1000..=1360).contains(&dir) {
            return (1000 - dir) as f32;
        }
        if (2000..=2360).contains(&dir) {
            return (2000 - dir) as f32;
        }
    }
    cut_direction_angle(dir)
}

/// NoteCutDirectionExtensions.Direction + the mod's postfix.
pub fn direction(me: Me, dir: i32) -> Vec2 {
    if me.active && precise_cut(dir) {
        let v = euler_deg(0.0, 0.0, rotation_angle(me, dir)) * Vec3::NEG_Y;
        Vec2::new(v.x, v.y)
    } else {
        cut_direction_vector(dir)
    }
}

/// ColorNoteVisuals + the mod's transpiler: the dot for Any and, with the mod active, 2000..=2360.
pub fn is_dot(me: Me, dir: i32) -> bool {
    dir == CUT_ANY || (me.active && (2000..=2360).contains(&dir))
}

/// SliderMeshController.CutDirectionToControlPointPosition + the mod's postfix (no angle offset, no -1e-5 z); None =
/// the base function.
pub fn control_point(me: Me, dir: i32) -> Option<Vec3> {
    if me.active && precise_cut(dir) {
        Some(euler_deg(0.0, 0.0, rotation_angle(me, dir)) * Vec3::NEG_Y)
    } else {
        None
    }
}

/// Get2DNoteOffset as the 1.40 game computes it while the beatmap is processed (the mod inactive): y is a switch there,
/// every layer above Upper at 1.45. Maps without the mod: the 1.44 functions (the same for layers 0..=2).
pub fn processor_note_offset(me: Me, index: i32, layer: i32) -> Vec2 {
    let y = if me.installed {
        match layer {
            0 => 0.25,
            1 => 0.85,
            _ => 1.45,
        }
    } else {
        movement::line_y(layer)
    };
    Vec2::new(movement::line_x(index), y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Me = Me { installed: true, active: true };
    const OFF: Me = Me { installed: false, active: false };

    fn reqs(r: &[&str]) -> Vec<String> {
        r.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn gate() {
        assert_eq!(Me::of(&reqs(&["Mapping Extensions"])), ON);
        assert_eq!(Me::of(&reqs(&["Noodle Extensions", "Mapping Extensions"])), ON);
        // a sub-capability alone: the mod was installed (the converters run) but Plugin.active stays false
        assert_eq!(Me::of(&reqs(&["Mapping Extensions-Precision Placement"])), Me { installed: true, active: false });
        assert_eq!(Me::of(&reqs(&["Chroma", "Noodle Extensions"])), OFF);
        assert_eq!(Me::of(&[]), OFF);
    }

    #[test]
    fn converters() {
        // without the mod: the base converters
        assert_eq!(note_line_layer(OFF, 1500), 0);
        assert_eq!(note_line_layer(OFF, -1), 0);
        assert_eq!(cut_direction(OFF, 1045), 8);
        assert_eq!(obstacle_line_layer(OFF, MapVersion::V3, 1500), 0);
        assert_eq!(v2_obstacle(OFF, 108514), None);
        assert_eq!(v2_spawn_rotation(OFF, 1100), 0);
        // with it
        assert_eq!(note_line_layer(ON, 1500), 1500);
        assert_eq!(note_line_layer(ON, -1), -1);
        assert_eq!(note_line_layer(ON, 2), 2);
        assert_eq!(obstacle_line_layer(ON, MapVersion::V3, 1500), 1500);
        assert_eq!(obstacle_line_layer(ON, MapVersion::V3, -2), 0);
        assert_eq!(obstacle_line_layer(ON, MapVersion::V4, -2), -2);
        assert_eq!(obstacle_line_layer(ON, MapVersion::V4, 4), 4);
        assert_eq!(cut_direction(ON, 1045), 1045);
        assert_eq!(cut_direction(ON, 2360), 2360);
        assert_eq!(cut_direction(ON, 1361), 8);
        assert_eq!(cut_direction(ON, 3), 3);
        assert_eq!(v2_spawn_rotation(ON, 1000), -360);
        assert_eq!(v2_spawn_rotation(ON, 1720), 360);
        assert_eq!(v2_spawn_rotation(ON, 3), -15);
    }

    #[test]
    fn v2_wall_types() {
        // base types stay with the base converter
        assert_eq!(v2_obstacle(ON, 0), None);
        assert_eq!(v2_obstacle(ON, 1), None);
        assert_eq!(v2_obstacle(ON, 4005001), None);
        // height only: 1000 flat, 2000 a full wall (5 layers), 4000 three full walls
        assert_eq!(v2_obstacle(ON, 1000), Some((1334, 1000)));
        assert_eq!(v2_obstacle(ON, 2000), Some((1334, 6000)));
        assert_eq!(v2_obstacle(ON, 4000), Some((1334, 16000)));
        // height + start: 108514 = height 104, start 513
        assert_eq!(v2_obstacle(ON, 108514), Some((4754, 1520)));
        assert_eq!(v2_obstacle(ON, 4001), Some((1334, 1000)));
        // the README's example: height 2300, start 300
        assert_eq!(v2_obstacle(ON, 2304301), Some((3334, 12500)));
    }

    #[test]
    fn positions() {
        // precise lanes 1000 / 2000 / 4000 = lanes 0 / 1 / 3; -1000 = lane 0; -1500 = lane -0.5
        for (precise_i, lane) in [(1000, 0), (2000, 1), (4000, 3), (-1000, 0)] {
            assert!((line_x(ON, precise_i) - movement::line_x(lane)).abs() < 1e-6, "{precise_i}");
        }
        assert!((line_x(ON, -1500) - (-1.2)).abs() < 1e-6);
        assert!((line_x(ON, 3250) - 0.45).abs() < 1e-6);
        // extended lanes as the base game
        assert_eq!(line_x(ON, 5), movement::line_x(5));
        // without the mod nothing changes
        assert_eq!(line_x(OFF, 1000), movement::line_x(1000));
        // precise layers 1000 / 2000 / 3000 = layers 0 / 1 / 2
        for (precise_l, layer) in [(1000, 0), (2000, 1), (3000, 2), (-1000, -2)] {
            assert!((line_y(ON, precise_l) - (0.25 + 0.6 * layer as f32)).abs() < 1e-6, "{precise_l}");
        }
        // extended layers: the linear continuation (bit-equal to the 1.44 formula)
        assert_eq!(line_y(ON, 3), movement::line_y(3));
        assert_eq!(line_y(ON, -1), movement::line_y(-1));
        assert_eq!(line_y(OFF, 1500), movement::line_y(1500));
        // the highest jump: 1000 -> 0.9 (the base Base row is 0.85), 2000 -> 1.4, 3000 -> 1.9; layer 3 -> 2.4
        assert!((highest_jump_y(ON, 1000, 0.0) - 0.9).abs() < 1e-6);
        assert!((highest_jump_y(ON, 2000, 0.1) - 1.5).abs() < 1e-6);
        assert!((highest_jump_y(ON, 3000, 0.0) - 1.9).abs() < 1e-6);
        assert!((highest_jump_y(ON, 3, 0.0) - 2.4).abs() < 1e-6);
        assert_eq!(highest_jump_y(ON, 2, 0.2), st(d(1.9) + d(0.2)));
        // the normal values are bit-identical with the mod on and off
        for layer in 0..=2 {
            for bj in 0..=2 {
                assert_eq!(gravity_base(ON, layer, bj, 0.13), movement::gravity_base(layer, bj, 0.13));
            }
            for lane in 0..=3 {
                assert_eq!(note_offset(ON, lane, layer), movement::note_offset(lane, layer));
            }
        }
    }

    #[test]
    fn walls() {
        assert_eq!(obstacle_width_lanes(ON, 1500), 0.5);
        assert_eq!(obstacle_width_lanes(ON, 3000), 2.0);
        assert_eq!(obstacle_width_lanes(ON, -1500), -0.5);
        assert_eq!(obstacle_width_lanes(ON, 2), 2.0);
        assert_eq!(obstacle_width_lanes(OFF, 1500), 1500.0);
        // ObstacleController.Init: precise heights, heights > 2 uncapped, small heights keep the spawn height
        assert!((obstacle_height(ON, 1520, 2.0) - 0.312).abs() < 1e-6);
        assert!((obstacle_height(ON, -1500, 2.0) - 0.3).abs() < 1e-6);
        assert!((obstacle_height(ON, 5, 2.9) - 3.0).abs() < 1e-6);
        assert_eq!(obstacle_height(ON, 1, 0.6), 0.6);
        assert_eq!(obstacle_height(OFF, 1520, 2.0), 2.0);
    }

    #[test]
    fn mirror() {
        // a left-handed replay recorded lane 4000 as -1000 and 2000 as 3000
        assert_eq!(mirror_line_index(ON, 4000), -1000);
        assert_eq!(mirror_line_index(ON, 2000), 3000);
        assert_eq!(mirror_line_index(ON, 3250), 1750);
        assert_eq!(mirror_line_index(ON, 4500), -1500);
        assert_eq!(mirror_line_index(ON, -1500), 4500);
        assert_eq!(mirror_line_index(ON, 7000), -4000);
        // mirrored lanes are the mirror image of the lane positions
        for i in [1000, 1750, 2000, 3250, 4000, 4500, 6500, 7000, -1000, -1500, -3500] {
            let m = mirror_line_index(ON, i);
            assert!((line_x(ON, m) + line_x(ON, i)).abs() < 1e-5, "{i} -> {m}");
        }
        // extended and normal lanes as the base game
        assert_eq!(mirror_line_index(ON, 5), -2);
        assert_eq!(mirror_line_index(ON, -1), 4);
        assert_eq!(mirror_line_index(ON, 1), 2);
        assert_eq!(mirror_line_index(OFF, 4000), -3997);
        // walls: lane 2.5 (3500), 0.5 wide (1500) spans 2.5..3 -> mirrored 1..1.5 = 2000
        assert_eq!(mirror_obstacle_line_index(ON, 3500, 1500), 2000);
        assert_eq!(mirror_obstacle_line_index(ON, -3500, 1500), 7000);
        assert_eq!(mirror_obstacle_line_index(ON, 2, 1500), 2500);
        assert_eq!(mirror_obstacle_line_index(ON, 1, 2), 1);
        assert_eq!(mirror_obstacle_line_index(ON, 5, 1), -2);
        // the mirrored wall covers the mirror image of the span
        for (i, w) in [(3500, 1500), (-3500, 1500), (7000, 1500), (1000, 3000), (2500, 2000)] {
            let m = mirror_obstacle_line_index(ON, i, w);
            let left = |idx: i32| line_x(ON, idx) - 0.3;
            let span = obstacle_width_lanes(ON, w) * 0.6;
            assert!((left(m) + left(i) + span).abs() < 1e-5, "{i} {w} -> {m}");
        }
        assert_eq!(mirrored_precise_cut(1045), Some(1315));
        assert_eq!(mirrored_precise_cut(2090), Some(2270));
        assert_eq!(mirrored_precise_cut(7), None);
    }

    #[test]
    fn angles() {
        assert_eq!(rotation_angle(ON, 1000), 0.0);
        assert_eq!(rotation_angle(ON, 1090), -90.0);
        assert_eq!(rotation_angle(ON, 2180), -180.0);
        assert_eq!(rotation_angle(OFF, 1090), 0.0);
        assert_eq!(rotation_angle(ON, 2), -90.0);
        // 0 degrees = down, 90 = left, 180 = up (the base Left / Up angles give the same vectors)
        let close = |a: Vec2, b: Vec2| (a - b).length() < 1e-5;
        assert!(close(direction(ON, 1000), Vec2::new(0.0, -1.0)));
        assert!(close(direction(ON, 1090), Vec2::new(-1.0, 0.0)));
        assert!(close(direction(ON, 1180), Vec2::new(0.0, 1.0)));
        assert!(close(direction(ON, 2270), Vec2::new(1.0, 0.0)));
        assert_eq!(direction(OFF, 1090), Vec2::ZERO);
        assert!(is_dot(ON, 2045) && is_dot(ON, 8) && !is_dot(ON, 1045) && !is_dot(OFF, 2045));
        assert!(control_point(ON, 1090).is_some_and(|v| (v - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5));
        assert!(control_point(ON, 3).is_none());
    }

    #[test]
    fn processor_offsets() {
        // the 1.40 switch while the beatmap is processed
        assert_eq!(processor_note_offset(ON, 1000, 1500), Vec2::new(movement::line_x(1000), 1.45));
        assert_eq!(processor_note_offset(ON, 2, 1), Vec2::new(movement::line_x(2), movement::line_y(1)));
        for layer in 0..=2 {
            assert_eq!(processor_note_offset(ON, 1, layer), processor_note_offset(OFF, 1, layer));
        }
    }
}
