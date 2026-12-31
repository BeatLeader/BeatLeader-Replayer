use bsr_engine::overlay::Stroke;
use bsr_engine::side_views::FreeView;
use bsr_format::bsor::{NoteEventType, ReplayInfo};
use bsr_game::inspect::{
    flags, link_reach, Blade, BoxRules, CutCheck, CutReport, OrientedBox, BOMB_RADIUS,
};
use bsr_game::replay::{Pose, ReplayTrack};
use bsr_game::{FrameState, GameplayType, Level, Tracked};
use glam::{Mat4, Vec3};

use super::options::{Figures, InspectOptions, Markers};
use super::{blade_tip, Body};

type Color = [f32; 3];

const FINE: Color = [0.36, 0.86, 0.52];
const FLAGGED: Color = [1.0, 0.25, 0.29];
const UNSURE: Color = [1.0, 0.74, 0.25];
const PLAIN: Color = [0.92, 0.94, 0.97];
const GRID: Color = [0.55, 0.6, 0.68];

const NOTE_HALF: f32 = 0.249;
/// The arrow mesh's outline on the note's face.
const ARROW: [[f32; 2]; 5] = [
    [-0.15, 0.15],
    [0.15, 0.15],
    [0.15, 0.125],
    [0.0, 0.06],
    [-0.15, 0.125],
];
const FACE_Z: f32 = -0.2535;
const DOT_RADIUS: f32 = 0.079;
const LINK_HALF: Vec3 = Vec3::new(0.2, 0.05, 0.2);
/// Blade positions drawn between the two recorded ones.
const FAN: usize = 7;
/// A path drawn for longer than this at once is thinned out.
const MAX_PATH_POINTS: usize = 1500;
/// Seconds around a picked cut in which its figure shows, the others only faintly.
const PICKED_FOR: f32 = 1.5;
const BESIDE_PICKED: f32 = 0.2;

/// The saber's color, light enough to read on black.
pub(super) fn lifted(color: [f32; 4]) -> Color {
    let rgb = [color[0], color[1], color[2]].map(|c| c.clamp(0.0, 1.0));
    let brightest = rgb.iter().copied().fold(0.0, f32::max);
    if brightest < 0.05 {
        return PLAIN;
    }
    rgb.map(|c| 0.25 + 0.75 * c / brightest)
}

fn with(color: Color, alpha: f32) -> [f32; 4] {
    [color[0], color[1], color[2], alpha]
}

pub(super) struct Scene<'a> {
    pub out: &'a mut Vec<Stroke>,
    /// Noodle's player track, over everything recorded.
    pub player: Mat4,
    pub time: f32,
    pub colors: [Color; 2],
}

impl Scene<'_> {
    fn line(&mut self, a: Vec3, b: Vec3, width: f32, color: Color, alpha: f32) {
        self.out.push(Stroke::line(a, b, width, with(color, alpha)));
    }

    fn wire(&mut self, shape: &OrientedBox, width: f32, color: Color, alpha: f32) {
        let corners = shape.corners();
        for i in 0..8 {
            for bit in [1, 2, 4] {
                if i & bit == 0 {
                    self.line(corners[i], corners[i | bit], width, color, alpha);
                }
            }
        }
    }

    /// Dots on the head and the hands; `color`: another recording's.
    pub fn body(
        &mut self,
        body: &Body,
        markers: Markers,
        color: Option<Color>,
        first_person: bool,
    ) {
        let place = |player: Mat4, pose: Pose| {
            (
                player.transform_point3(pose.position),
                player.transform_point3(blade_tip(pose)),
            )
        };
        if !first_person {
            let (at, _) = place(self.player, body.head);
            let ahead = self
                .player
                .transform_point3(body.head.position + body.head.rotation * (Vec3::Z * 0.22));
            let color = color.unwrap_or(PLAIN);
            self.line(at, ahead, 3.0, color, 0.9);
            self.out
                .push(Stroke::dot(at, 12.0, with(color, 1.0)).radius(0.03));
        }
        for (hand, pose) in body.hands.into_iter().enumerate() {
            let color = color.unwrap_or(self.colors[hand]);
            let (hilt, tip) = place(self.player, pose);
            if markers == Markers::Blades {
                self.line(hilt, tip, 3.0, color, 0.85);
            }
            self.out
                .push(Stroke::dot(hilt, 7.0, with(color, 0.95)).radius(0.012));
            self.out
                .push(Stroke::dot(tip, 11.0, with(color, 1.0)).radius(0.02));
        }
    }

    pub fn links(&mut self, a: &Body, b: &Body) {
        let pairs = [
            (a.head.position, b.head.position),
            (a.hands[0].position, b.hands[0].position),
            (a.hands[1].position, b.hands[1].position),
            (blade_tip(a.hands[0]), blade_tip(b.hands[0])),
            (blade_tip(a.hands[1]), blade_tip(b.hands[1])),
        ];
        for (a, b) in pairs {
            let distance = a.distance(b);
            if distance > 0.002 {
                let color = if distance > 0.02 { FLAGGED } else { UNSURE };
                let (a, b) = (
                    self.player.transform_point3(a),
                    self.player.transform_point3(b),
                );
                self.line(a, b, 3.5, color, 0.95);
            }
        }
    }

    /// `strength`: 1, less beside a picked cut.
    pub fn boxes(&mut self, frame: &FrameState, level: &Level, info: &ReplayInfo, strength: f32) {
        let rules = BoxRules::of(info);
        for note in frame.notes.iter().filter(|note| note.visible) {
            if note.gameplay == GameplayType::Bomb {
                self.ball(note.world, BOMB_RADIUS, FLAGGED, 0.8 * strength);
                continue;
            }
            let good = rules
                .good(
                    note.gameplay,
                    note.cut_direction,
                    link_reach(level, note.note),
                )
                .place(note.world);
            let bad = rules.bad(note.gameplay).place(note.world);
            self.wire(&good, 1.5, PLAIN, 0.7 * strength);
            self.wire(&bad, 1.0, UNSURE, 0.5 * strength);
        }
    }

    fn ball(&mut self, world: Mat4, radius: f32, color: Color, alpha: f32) {
        const STEPS: usize = 24;
        for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
            let at = |k: usize| {
                let angle = k as f32 / STEPS as f32 * std::f32::consts::TAU;
                world.transform_point3((u * angle.cos() + v * angle.sin()) * radius)
            };
            for k in 0..STEPS {
                self.line(at(k), at(k + 1), 1.0, color, alpha);
            }
        }
    }

    fn age(&self, check: &CutCheck) -> f32 {
        self.time - check.blade.map_or(check.time, |blade| blade.time)
    }

    /// How strong everything beside the picked cut is drawn.
    pub fn beside_picked(&self, report: Option<&CutReport>, picked: Option<u32>) -> f32 {
        let check = report.and_then(|report| report.cuts.get(picked? as usize));
        match check.map(|check| self.age(check).abs()) {
            Some(age) if age <= PICKED_FOR => BESIDE_PICKED,
            _ => 1.0,
        }
    }

    pub fn cuts(
        &mut self,
        level: &Level,
        report: &CutReport,
        options: &InspectOptions,
        picked: Option<u32>,
    ) {
        let strength = self.beside_picked(Some(report), picked);
        for check in &report.cuts {
            let age = self.age(check);
            let chosen = picked == Some(check.event) && age.abs() <= PICKED_FOR;
            let shown = match options.cuts {
                Figures::None => false,
                Figures::Flagged => check.flags & flags::FINDINGS != 0,
                Figures::All => check.blade.is_some(),
            };
            let fresh = shown && options.hold > 0.0 && (-1e-3..=options.hold).contains(&age);
            if chosen {
                self.figure(level, check, 1.0, true);
            } else if fresh {
                let left = 1.0 - age.max(0.0) / options.hold;
                self.figure(level, check, (left * 2.5).min(1.0) * strength, false);
            }
        }
    }

    fn figure(&mut self, level: &Level, check: &CutCheck, alpha: f32, chosen: bool) {
        let Some(note) = check.note.map(|index| &level.notes[index as usize]) else {
            return;
        };
        let color = if check.flags & flags::FINDINGS != 0 {
            FLAGGED
        } else if check.kind != NoteEventType::Good || check.flags & flags::UNMATCHED != 0 {
            UNSURE
        } else {
            FINE
        };
        if let Some(place) = check.place {
            self.note(
                place,
                note.gameplay,
                note.cut_direction,
                note.color as i32,
                alpha,
            );
        }
        let Some(blade) = &check.blade else {
            return;
        };
        self.wire(&blade.target, if chosen { 2.5 } else { 2.0 }, color, alpha);
        let saber = check.hand.map_or(PLAIN, |hand| self.colors[hand]);
        self.fan(&blade.previous, &blade.current, saber, alpha);
        if chosen {
            self.wire(&blade.sweep, 1.0, PLAIN, 0.6 * alpha);
            if let Some(cut) = check.cut {
                let at = Vec3::new(cut.cut_point.x, cut.cut_point.y, cut.cut_point.z);
                self.out.push(Stroke::dot(at, 7.0, with(PLAIN, alpha)));
            }
        }
        if blade.gap > 0.0 {
            self.line(blade.on_blade, blade.on_box, 3.5, color, alpha);
            for end in [blade.on_blade, blade.on_box] {
                self.out.push(Stroke::dot(end, 9.0, with(color, alpha)));
            }
        }
        if check.flags & flags::DIRECTION != 0 || chosen {
            let way = blade.current.tip - blade.previous.tip;
            if way.length() > 1e-3 {
                let to = blade.current.tip + way.normalize() * 0.12;
                self.arrow(
                    blade.current.tip,
                    to,
                    way.cross(blade.current.tip - blade.current.hilt),
                    color,
                    alpha,
                );
            }
        }
    }

    fn arrow(&mut self, from: Vec3, to: Vec3, normal: Vec3, color: Color, alpha: f32) {
        let way = to - from;
        let side = way.cross(normal).normalize_or_zero() * way.length() * 0.3;
        let back = to - way * 0.35;
        self.line(from, to, 2.5, color, alpha);
        self.line(to, back + side, 2.5, color, alpha);
        self.line(to, back - side, 2.5, color, alpha);
    }

    fn fan(&mut self, previous: &Blade, current: &Blade, color: Color, alpha: f32) {
        self.line(previous.hilt, previous.tip, 1.5, color, 0.55 * alpha);
        for k in 1..FAN {
            let along = k as f32 / FAN as f32;
            let (hilt, tip) = (
                previous.hilt.lerp(current.hilt, along),
                previous.tip.lerp(current.tip, along),
            );
            self.line(hilt, tip, 1.0, color, 0.22 * alpha);
        }
        self.line(previous.tip, current.tip, 1.5, color, 0.55 * alpha);
        self.line(previous.hilt, current.hilt, 1.5, color, 0.55 * alpha);
        self.line(current.hilt, current.tip, 4.0, color, alpha);
    }

    /// The note's own shape, as its cut left it.
    fn note(
        &mut self,
        place: Mat4,
        gameplay: GameplayType,
        direction: i32,
        color: i32,
        alpha: f32,
    ) {
        let color = usize::try_from(color)
            .ok()
            .and_then(|k| self.colors.get(k).copied())
            .unwrap_or(PLAIN);
        let half = match gameplay {
            GameplayType::Bomb => return self.ball(place, BOMB_RADIUS, PLAIN, 0.6 * alpha),
            GameplayType::BurstSliderElement => LINK_HALF,
            _ => Vec3::splat(NOTE_HALF),
        };
        let scale = |axis: glam::Vec4| axis.truncate().length();
        let body = OrientedBox {
            center: place.w_axis.truncate(),
            axes: [place.x_axis, place.y_axis, place.z_axis]
                .map(|axis| axis.truncate().normalize_or_zero()),
            half: [
                half.x * scale(place.x_axis),
                half.y * scale(place.y_axis),
                half.z * scale(place.z_axis),
            ],
        };
        self.wire(&body, 1.5, color, 0.75 * alpha);
        if gameplay == GameplayType::BurstSliderElement || direction == 8 {
            let radius = if direction == 8 && gameplay != GameplayType::BurstSliderElement {
                DOT_RADIUS
            } else {
                0.03
            };
            let face = place.transform_point3(Vec3::new(0.0, 0.0, -half.z - 0.004));
            self.out.push(
                Stroke::line(face, face, 1.0, with(PLAIN, 0.8 * alpha))
                    .radius(radius * scale(place.x_axis)),
            );
            return;
        }
        for k in 0..ARROW.len() {
            let at = |k: usize| {
                let [x, y] = ARROW[k % ARROW.len()];
                place.transform_point3(Vec3::new(x, y, FACE_Z))
            };
            self.line(at(k), at(k + 1), 2.0, PLAIN, 0.9 * alpha);
        }
    }

    pub fn paths(
        &mut self,
        track: &ReplayTrack,
        offset: f32,
        options: &InspectOptions,
        color: Option<Color>,
    ) {
        let now = self.time + offset;
        if options.path > 0.0 || options.ahead > 0.0 {
            let part = [now - options.path, now + options.ahead];
            for hand in 0..3 {
                let color = color.unwrap_or(*self.colors.get(hand).unwrap_or(&PLAIN));
                let fade = |time: f32| {
                    if time <= now {
                        0.9 * (1.0 - (now - time) / options.path.max(1e-3)).clamp(0.05, 1.0)
                    } else {
                        0.3
                    }
                };
                self.path(track, hand, true, part, 2.5, color, options.frames, fade);
                if options.hilts && hand < 2 {
                    self.path(track, hand, false, part, 1.5, color, options.frames, fade);
                }
            }
        }
        if let (Some((part, hand)), None) = (options.highlight, color) {
            self.path(track, hand, true, part, 4.0, FLAGGED, true, |_| 0.95);
        }
    }

    /// The way of a blade's tip (or its hilt), or of the head as hand 2, through every recorded frame.
    #[allow(clippy::too_many_arguments)]
    fn path(
        &mut self,
        track: &ReplayTrack,
        hand: usize,
        tip: bool,
        [from, to]: [f32; 2],
        width: f32,
        color: Color,
        frames: bool,
        alpha: impl Fn(f32) -> f32,
    ) {
        let first = track.lower_bound(from);
        let end = track.times.partition_point(|&time| time <= to);
        if end <= first {
            return;
        }
        let which = [Tracked::Left, Tracked::Right, Tracked::Head][hand];
        let step = (end - first).div_ceil(MAX_PATH_POINTS);
        let mut before: Option<(Vec3, f32)> = None;
        for frame in (first..end).step_by(step) {
            let pose = track.frame_pose(frame, which);
            let at = if tip && hand < 2 {
                blade_tip(pose)
            } else {
                pose.position
            };
            let at = self.player.transform_point3(at);
            let alpha = alpha(track.times[frame]);
            if let Some((last, last_alpha)) = before {
                self.out
                    .push(Stroke::line(last, at, width, with(color, last_alpha)).fading_to(alpha));
            }
            if frames && step == 1 {
                self.out
                    .push(Stroke::dot(at, width + 2.5, with(color, alpha)).outlined(0.0));
            }
            before = Some((at, alpha));
        }
    }

    pub fn floor(&mut self) {
        for k in -4..=4 {
            let x = k as f32 * 0.5;
            let alpha = if k == 0 { 0.5 } else { 0.22 };
            self.line(
                Vec3::new(x, 0.0, -1.0),
                Vec3::new(x, 0.0, 5.0),
                1.0,
                GRID,
                alpha,
            );
        }
        for k in -2..=10 {
            let z = k as f32 * 0.5;
            let alpha = if k == 0 { 0.5 } else { 0.22 };
            self.line(
                Vec3::new(-2.0, 0.0, z),
                Vec3::new(2.0, 0.0, z),
                1.0,
                GRID,
                alpha,
            );
        }
    }

    /// A ruled sheet behind everything in the free view, at whole steps of the room's own axes.
    pub fn grid(&mut self, view: &FreeView) {
        let forward = view.rotation() * Vec3::Z;
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let deep = (0..3)
            .max_by(|&a, &b| {
                let along = |axis: usize| forward.dot(axes[axis]).abs();
                along(a).total_cmp(&along(b))
            })
            .unwrap_or(2);
        let along = forward.dot(axes[deep]);
        // turned far off the axes a sheet would cut through the scene
        if along.abs() < 0.94 {
            return;
        }
        let step = match view.half_height {
            half if half < 0.12 => 0.01,
            half if half < 0.6 => 0.05,
            half if half < 2.5 => 0.25,
            half if half < 12.0 => 1.0,
            _ => 5.0,
        };
        let sheet = view.target[deep] + along.signum() * view.depth * 0.9;
        let reach = view.half_height * 2.6;
        let sides = [(deep + 1) % 3, (deep + 2) % 3];
        for (across, other) in [(sides[0], sides[1]), (sides[1], sides[0])] {
            let first = ((view.target[across] - reach) / step).ceil() as i32;
            let last = ((view.target[across] + reach) / step).floor() as i32;
            for k in first..=last {
                let mut from = Vec3::ZERO;
                from[deep] = sheet;
                from[across] = k as f32 * step;
                let mut to = from;
                from[other] = view.target[other] - reach;
                to[other] = view.target[other] + reach;
                let alpha = match k {
                    0 => 0.6,
                    k if k % 4 == 0 => 0.32,
                    _ => 0.16,
                };
                self.line(from, to, 1.0, GRID, alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(out: &mut Vec<Stroke>) -> Scene<'_> {
        Scene {
            out,
            player: Mat4::IDENTITY,
            time: 1.0,
            colors: [[1.0, 0.2, 0.2], [0.2, 0.4, 1.0]],
        }
    }

    #[test]
    fn dots_leave_the_blades_out_and_the_own_head_in_first_person() {
        let body = Body {
            head: Pose::default(),
            hands: [Pose::default(); 2],
        };
        let mut out = Vec::new();
        scene(&mut out).body(&body, Markers::Dots, None, true);
        assert_eq!(out.len(), 4);
        out.clear();
        scene(&mut out).body(&body, Markers::Blades, None, false);
        assert_eq!(out.len(), 8);
    }

    #[test]
    fn links_only_join_points_that_are_apart() {
        let body = Body {
            head: Pose::default(),
            hands: [Pose::default(); 2],
        };
        let mut other = body;
        other.hands[1].position.y = 0.1;
        let mut out = Vec::new();
        scene(&mut out).links(&body, &body);
        assert!(out.is_empty());
        scene(&mut out).links(&body, &other);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn the_grid_only_shows_along_the_room() {
        let mut view = FreeView {
            target: Vec3::new(0.0, 1.2, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            half_height: 1.0,
            depth: 10.0,
            objects_only: true,
        };
        let mut out = Vec::new();
        scene(&mut out).grid(&view);
        assert!(!out.is_empty() && out.iter().all(|s| s.from[2] == 9.0 && s.to[2] == 9.0));
        out.clear();
        view.yaw = 45.0;
        scene(&mut out).grid(&view);
        assert!(out.is_empty());
    }
}
