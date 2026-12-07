//! Auto-framing. Pairs of near-orthographic probe renders of the subject at frame 0 on black, from above and from the
//! front, give the footprint it sweeps on the turntable (a vertical cylinder about the middle of its top view) and its
//! height. Probes during a turn widen it for parts that swing out of the rest pose's shape. The camera is the nearest
//! that keeps that cylinder in view.

use bsr_engine::Camera;
use glam::{Quat, Vec3};

pub const PROBE_SIZE: u32 = 256;
/// Narrow enough that depth barely changes the scale.
const PROBE_FOV: f32 = 4.0;
/// Below this an 8-bit channel is the dither on black.
const FLOOR: u8 = 6;
/// A pixel counts from this fraction of the bright pixels' level: the bloom's halo around a bright part doesn't.
const RELATIVE: f32 = 0.15;
/// Stray particles: the fraction of pixels left out at each end of a range.
const TRIM: f32 = 0.003;
/// The probe window's span, metres.
const MIN_COVERAGE: f32 = 0.02;
const MAX_COVERAGE: f32 = 40.0;
/// Probe pairs at most: the window doubles while the subject reaches its edge, then closes in on it.
const MAX_ROUNDS: usize = 6;
/// The window around the subject's extent once it's measured.
const PADDING: f32 = 1.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    /// Looking down, +Z up the image.
    Top,
    /// Looking along +Z.
    Front,
}

/// The subject's points in a probe: [`points`] or [`solid_points`].
pub type Pick = fn(&[u8], Vec3, View, f32) -> Vec<[f32; 2]>;

/// A probe camera over `coverage` metres around `center`.
pub fn probe_camera(center: Vec3, view: View, coverage: f32) -> Camera {
    let distance = coverage * 0.5 / (PROBE_FOV.to_radians() * 0.5).tan();
    let (position, rotation) = match view {
        View::Top => (center + Vec3::Y * distance, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        View::Front => (center - Vec3::Z * distance, Quat::IDENTITY),
    };
    Camera { position, rotation, fov_y: PROBE_FOV, near: distance * 0.25, far: distance * 4.0 }
}

/// The subject's pixels in a probe.
fn mask(rgba: &[u8]) -> Vec<bool> {
    let level: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[0].max(p[1]).max(p[2])).collect();
    let mut bright: Vec<u8> = level.iter().copied().filter(|&v| v > FLOOR).collect();
    if bright.is_empty() {
        return vec![false; level.len()];
    }
    bright.sort_unstable();
    let reference = bright[((bright.len() - 1) as f32 * 0.99) as usize] as f32;
    let threshold = (reference * RELATIVE).max(FLOOR as f32 + 1.0);
    level.iter().map(|&v| v as f32 >= threshold).collect()
}

/// The pixels of `mask` as points on the probe's plane through `center`: (x, z) from above, (x, y) from the front.
fn to_points(mask: &[bool], center: Vec3, view: View, coverage: f32) -> Vec<[f32; 2]> {
    let n = PROBE_SIZE as f32;
    let px = coverage / n;
    let (u0, v0) = match view {
        View::Top => (center.x, center.z),
        View::Front => (center.x, center.y),
    };
    mask.iter()
        .enumerate()
        .filter(|(_, &on)| on)
        .map(|(i, _)| {
            let (col, row) = ((i as u32 % PROBE_SIZE) as f32, (i as u32 / PROBE_SIZE) as f32);
            [u0 + (col + 0.5 - n * 0.5) * px, v0 + (n * 0.5 - row - 0.5) * px]
        })
        .collect()
}

/// The subject's pixels in a probe as points on the probe's plane.
pub fn points(rgba: &[u8], center: Vec3, view: View, coverage: f32) -> Vec<[f32; 2]> {
    to_points(&mask(rgba), center, view, coverage)
}

/// Only the pixels of cells at least half covered: solid parts, not a spray of particles.
pub fn solid_points(rgba: &[u8], center: Vec3, view: View, coverage: f32) -> Vec<[f32; 2]> {
    const CELL: u32 = 4;
    let cells = PROBE_SIZE / CELL;
    let cell = |i: usize| (i as u32 / PROBE_SIZE / CELL * cells + i as u32 % PROBE_SIZE / CELL) as usize;
    let m = mask(rgba);
    let mut count = vec![0u32; (cells * cells) as usize];
    for i in (0..m.len()).filter(|&i| m[i]) {
        count[cell(i)] += 1;
    }
    let solid: Vec<bool> = (0..m.len()).map(|i| m[i] && count[cell(i)] * 2 >= CELL * CELL).collect();
    to_points(&solid, center, view, coverage)
}

/// The range of one coordinate, `TRIM` left out at each end.
pub fn range(points: &[[f32; 2]], axis: usize) -> Option<[f32; 2]> {
    let mut v: Vec<f32> = points.iter().map(|p| p[axis]).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    let at = |q: f32| v[((v.len() - 1) as f32 * q).round() as usize];
    Some([at(TRIM), at(1.0 - TRIM)])
}

/// The radius about `center` (x, z) holding all but `TRIM` of the points.
pub fn radius(points: &[[f32; 2]], center: [f32; 2]) -> f32 {
    let mut d: Vec<f32> = points.iter().map(|p| ((p[0] - center[0]).powi(2) + (p[1] - center[1]).powi(2)).sqrt()).collect();
    if d.is_empty() {
        return 0.0;
    }
    d.sort_by(f32::total_cmp);
    d[((d.len() - 1) as f32 * (1.0 - TRIM)).round() as usize]
}

/// The cylinder the subject sweeps: about the vertical through `axis` (its x, z; y the middle), `radius`, from `y[0]`
/// to `y[1]`.
#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub axis: Vec3,
    pub radius: f32,
    pub y: [f32; 2],
}

impl Sweep {
    /// The sweep of the same subject (`top`: its top view's points) turning about the vertical through `pivot`.
    pub fn about(&self, pivot: Vec3, top: &[[f32; 2]]) -> Sweep {
        Sweep { axis: Vec3::new(pivot.x, self.axis.y, pivot.z), radius: radius(top, [pivot.x, pivot.z]), y: self.y }
    }

    /// Takes in what a probe pair of the turning subject shows outside the sweep (a part swinging out): `look` gives
    /// the points of a window about the rest sweep `rest`, which doubles while they reach its edge. Returns the probe
    /// pairs taken.
    pub fn widen(&mut self, rest: &Sweep, mut look: impl FnMut(Vec3, f32) -> (Vec<[f32; 2]>, Vec<[f32; 2]>)) -> usize {
        let center = Vec3::new(rest.axis.x, (rest.y[0] + rest.y[1]) * 0.5, rest.axis.z);
        let mut coverage = ((rest.radius * 2.0).max(rest.y[1] - rest.y[0]) * PADDING * 1.2).clamp(MIN_COVERAGE, MAX_COVERAGE);
        for round in 1..=3 {
            let (top, front) = look(center, coverage);
            let ranges = (range(&top, 0), range(&top, 1), range(&front, 1));
            let (Some(x), Some(z), Some(y)) = ranges else { return round };
            let inner = coverage * 0.5 - 2.0 * coverage / PROBE_SIZE as f32;
            let outside = |r: [f32; 2], c: f32| r[0] < c - inner || r[1] > c + inner;
            if round < 3 && coverage < MAX_COVERAGE && (outside(x, center.x) || outside(z, center.z) || outside(y, center.y)) {
                coverage = (coverage * 2.0).min(MAX_COVERAGE);
                continue;
            }
            self.radius = self.radius.max(radius(&top, [self.axis.x, self.axis.z]));
            self.y = [self.y[0].min(y[0]), self.y[1].max(y[1])];
            return round;
        }
        3
    }
}

/// The sweep from probe pairs (`look`: the top and front views' points of a window `coverage` metres wide about a
/// center) starting at `start`: the window doubles while the subject reaches its edge (a coarse first window can
/// underrate a small subject by pixels) and closes in while the subject is well inside it; with the last top view's
/// points. None when nothing shows.
pub fn measure(start: Vec3, coverage: f32, mut look: impl FnMut(Vec3, f32) -> (Vec<[f32; 2]>, Vec<[f32; 2]>)) -> Option<(Sweep, Vec<[f32; 2]>)> {
    let (mut center, mut coverage) = (start, coverage);
    for round in 0..MAX_ROUNDS {
        let (top, front) = look(center, coverage);
        let (Some(x), Some(z), Some(y)) = (range(&top, 0), range(&top, 1), range(&front, 1)) else { return None };
        let px = coverage / PROBE_SIZE as f32;
        let inner = coverage * 0.5 - 2.0 * px;
        let outside = |r: [f32; 2], c: f32| r[0] < c - inner || r[1] > c + inner;
        let touches = outside(x, center.x) || outside(z, center.z) || outside(y, center.y);
        let mid = Vec3::new((x[0] + x[1]) * 0.5, (y[0] + y[1]) * 0.5, (z[0] + z[1]) * 0.5);
        let extent = (x[1] - x[0]).max(y[1] - y[0]).max(z[1] - z[0]) + 4.0 * px;
        let fitted = (extent * PADDING).clamp(MIN_COVERAGE, MAX_COVERAGE);
        let last = round + 1 == MAX_ROUNDS;
        if touches && coverage < MAX_COVERAGE && !last {
            (center, coverage) = (mid, (coverage * 2.0).min(MAX_COVERAGE));
        } else if !touches && fitted * 1.25 < coverage && !last {
            (center, coverage) = (mid, fitted);
        } else {
            let axis = [(x[0] + x[1]) * 0.5, (z[0] + z[1]) * 0.5];
            return Some((Sweep { axis: Vec3::new(axis[0], mid.y, axis[1]), radius: radius(&top, axis), y }, top));
        }
    }
    None
}

/// The subject's extent in a `w` x `h` image: NDC x0, x1, y0, y1 (y up), `TRIM` left out at each end. None when nothing
/// shows.
pub fn image_bounds(rgba: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
    let points: Vec<[f32; 2]> = mask(rgba)
        .iter()
        .enumerate()
        .filter(|(_, &on)| on)
        .map(|(i, _)| {
            let (col, row) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
            [(col + 0.5) / w as f32 * 2.0 - 1.0, 1.0 - (row + 0.5) / h as f32 * 2.0]
        })
        .collect();
    let (x, y) = (range(&points, 0)?, range(&points, 1)?);
    Some([x[0], x[1], y[0], y[1]])
}

/// What frame 0 shows of the subject: the point on the ray through the middle of its image at the depth it was seen
/// at, and its half-size there (metres across, up).
#[derive(Clone, Copy, Debug)]
pub struct Subject {
    pub anchor: Vec3,
    pub half: [f32; 2],
}

impl Subject {
    /// From its image `bounds` (NDC, [`image_bounds`]) through `camera` at `aspect`, `depth` metres ahead.
    pub fn seen(camera: &Camera, aspect: f32, bounds: [f32; 4], depth: f32) -> Subject {
        let ty = (camera.fov_y.to_radians() * 0.5).tan();
        let tx = ty * aspect;
        let (forward, right, up) = (camera.rotation * Vec3::Z, camera.rotation * Vec3::X, camera.rotation * Vec3::Y);
        let (u, v) = ((bounds[0] + bounds[1]) * 0.5 * tx, (bounds[2] + bounds[3]) * 0.5 * ty);
        Subject {
            anchor: camera.position + (forward + right * u + up * v) * depth,
            half: [(bounds[1] - bounds[0]) * 0.5 * tx * depth, (bounds[3] - bounds[2]) * 0.5 * ty * depth],
        }
    }
}

/// The vertical to turn about so that the subject turns about itself in the middle of the image of a camera looking at
/// frame 0's subject `elevation` degrees down: through the line the camera looks along (seen from above), where the
/// subject (`top`: its top view's points) crosses it, at the middle of its depth there. Where nothing crosses it, the
/// point of that line nearest the sweep's axis.
pub fn pivot(sweep: &Sweep, subject: &Subject, elevation: f32, top: &[[f32; 2]]) -> Vec3 {
    let forward = Quat::from_rotation_x(elevation.to_radians()) * Vec3::Z;
    let along = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::Z);
    let across = Vec3::new(along.z, 0.0, -along.x);
    let anchor = Vec3::new(subject.anchor.x, sweep.axis.y, subject.anchor.z);
    let flat = |p: &[f32; 2]| Vec3::new(p[0], anchor.y, p[1]) - anchor;
    let (lo, hi) = top.iter().map(|p| flat(p).dot(across)).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let mut band = ((hi - lo) * 0.01).max(1e-3);
    for _ in 0..5 {
        let mut depths: Vec<f32> = top.iter().map(flat).filter(|v| v.dot(across).abs() <= band).map(|v| v.dot(along)).collect();
        if !depths.is_empty() {
            depths.sort_by(f32::total_cmp);
            return anchor + along * depths[depths.len() / 2];
        }
        band *= 2.0;
    }
    anchor + along * (sweep.axis - anchor).dot(along)
}

/// The camera of [`fit`] brought `zoom` times closer to the sweep, and with `subject` looking at frame 0's subject
/// instead: never so close that it leaves the `1 - margin` of the image.
#[allow(clippy::too_many_arguments)]
pub fn frame(sweep: &Sweep, subject: Option<&Subject>, elevation: f32, fov_y: f32, aspect: f32, margin: f32, zoom: f32) -> Camera {
    let mut camera = fit(sweep, elevation, fov_y, aspect, margin);
    let forward = camera.rotation * Vec3::Z;
    let distance = (sweep.axis - camera.position).dot(forward);
    match subject {
        Some(s) => {
            let ty = (fov_y.to_radians() * 0.5).tan();
            let fill = 1.0 - margin;
            let d = (distance / zoom).max(s.half[0] / (ty * aspect * fill)).max(s.half[1] / (ty * fill));
            camera.position = s.anchor - forward * d;
        }
        None => camera.position += forward * (distance - distance / zoom),
    }
    camera
}

/// The camera looking down `elevation` degrees at the sweep's middle from the nearest distance that keeps the whole
/// cylinder within `1 - margin` of the image's edges, centered.
pub fn fit(sweep: &Sweep, elevation: f32, fov_y: f32, aspect: f32, margin: f32) -> Camera {
    let rotation = Quat::from_rotation_x(elevation.to_radians());
    let (forward, right, up) = (rotation * Vec3::Z, rotation * Vec3::X, rotation * Vec3::Y);
    let r = sweep.radius.max(0.01);
    let rim: Vec<Vec3> = (0..96)
        .flat_map(|i| {
            let a = i as f32 / 96.0 * std::f32::consts::TAU;
            let p = Vec3::new(sweep.axis.x + r * a.cos(), 0.0, sweep.axis.z + r * a.sin());
            [Vec3::new(p.x, sweep.y[0], p.z), Vec3::new(p.x, sweep.y[1], p.z)]
        })
        .collect();
    let ty = (fov_y.to_radians() * 0.5).tan();
    let tx = ty * aspect;
    // the rim's image bounds from `position`: x0, x1, y0, y1 in NDC; None with a point behind the near plane
    let bounds = |position: Vec3| -> Option<[f32; 4]> {
        let mut b = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
        for p in &rim {
            let v = *p - position;
            let z = v.dot(forward);
            if z < 0.05 {
                return None;
            }
            let (x, y) = (v.dot(right) / (z * tx), v.dot(up) / (z * ty));
            b = [b[0].min(x), b[1].max(x), b[2].min(y), b[3].max(y)];
        }
        Some(b)
    };
    // at `distance`, the camera moved across so the rim's image is centered, and how far out its image reaches
    let place = |distance: f32| -> (Vec3, f32) {
        let mut position = sweep.axis - forward * distance;
        for _ in 0..6 {
            let Some(b) = bounds(position) else { return (position, f32::MAX) };
            position += right * ((b[0] + b[1]) * 0.5 * tx * distance) + up * ((b[2] + b[3]) * 0.5 * ty * distance);
        }
        match bounds(position) {
            Some(b) => (position, b.iter().map(|v| v.abs()).fold(0.0, f32::max)),
            None => (position, f32::MAX),
        }
    };
    let (mut near, mut far) = (r * 0.5, 1000.0f32);
    for _ in 0..48 {
        let mid = (near * far).sqrt();
        if place(mid).1 <= 1.0 - margin {
            far = mid;
        } else {
            near = mid;
        }
    }
    let (position, _) = place(far);
    Camera { position, rotation, fov_y, near: 0.01, far: (far + r) * 4.0 + 10.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_the_rim_in_view() {
        let sweep = Sweep { axis: Vec3::new(0.3, 1.2, 0.8), radius: 0.7, y: [1.0, 1.4] };
        let cam = fit(&sweep, 12.0, 40.0, 16.0 / 9.0, 0.08);
        let vp = cam.projection(16.0 / 9.0) * cam.view();
        let mut reach = 0.0f32;
        for i in 0..360 {
            let a = (i as f32).to_radians();
            for y in sweep.y {
                let c = vp * Vec3::new(0.3 + 0.7 * a.cos(), y, 0.8 + 0.7 * a.sin()).extend(1.0);
                reach = reach.max((c.x / c.w).abs()).max((c.y / c.w).abs());
            }
        }
        assert!((0.9..=0.921).contains(&reach), "reach {reach}");
    }

    /// A 10 cm box off the first window's middle, reaching its edge: the window moves out to it, then closes in.
    #[test]
    fn measure_grows_then_closes_in() {
        let (lo, hi) = (Vec3::new(0.9, 1.0, 0.95), Vec3::new(1.0, 1.15, 1.05));
        let mut rounds = 0;
        let look = |c: Vec3, coverage: f32| {
            rounds += 1;
            let n = PROBE_SIZE as f32;
            let px = coverage / n;
            let at = |i: u32, c: f32| c + (i as f32 + 0.5 - n * 0.5) * px;
            let (mut top, mut front) = (Vec::new(), Vec::new());
            for i in 0..PROBE_SIZE {
                for j in 0..PROBE_SIZE {
                    let (u, v) = (at(i, c.x), at(j, 0.0));
                    if (lo.x..=hi.x).contains(&u) && (lo.z..=hi.z).contains(&(c.z + v)) {
                        top.push([u, c.z + v]);
                    }
                    if (lo.x..=hi.x).contains(&u) && (lo.y..=hi.y).contains(&(c.y + v)) {
                        front.push([u, c.y + v]);
                    }
                }
            }
            (top, front)
        };
        let (s, _) = measure(Vec3::new(0.5, 1.0, 1.0), 1.0, look).expect("a sweep");
        assert!(rounds >= 3, "rounds {rounds}");
        assert!((s.y[0] - 1.0).abs() < 0.003 && (s.y[1] - 1.15).abs() < 0.003, "{s:?}");
        assert!((s.axis.x - 0.95).abs() < 0.003 && (s.axis.z - 1.0).abs() < 0.003, "{s:?}");
        assert!((s.radius - 0.05 * 2f32.sqrt()).abs() < 0.004, "{s:?}");
    }

    /// Frame 0's subject seen left of the middle: the camera looks at it, as close as the zoom asks until the subject
    /// would leave the margin.
    #[test]
    fn frame_centers_frame_0_and_keeps_it_in() {
        let sweep = Sweep { axis: Vec3::new(0.3, 1.2, 0.8), radius: 0.6, y: [1.0, 1.4] };
        let aspect = 16.0 / 9.0;
        let seen_from = fit(&sweep, 12.0, 40.0, aspect, 0.08);
        let depth = (sweep.axis - seen_from.position).dot(seen_from.rotation * Vec3::Z);
        let subject = Subject::seen(&seen_from, aspect, [-0.7, 0.1, -0.5, 0.3], depth);
        let ndc = |cam: &Camera, p: Vec3| {
            let c = cam.projection(aspect) * cam.view() * p.extend(1.0);
            [c.x / c.w, c.y / c.w]
        };
        let (right, up) = (seen_from.rotation * Vec3::X, seen_from.rotation * Vec3::Y);
        for (zoom, capped) in [(1.2, false), (4.0, true)] {
            let cam = frame(&sweep, Some(&subject), 12.0, 40.0, aspect, 0.08, zoom);
            let c = ndc(&cam, subject.anchor);
            assert!(c[0].abs() < 1e-4 && c[1].abs() < 1e-4, "zoom {zoom}: {c:?}");
            let corner = ndc(&cam, subject.anchor + right * subject.half[0] + up * subject.half[1]);
            let reach = corner[0].abs().max(corner[1].abs());
            assert!(reach <= 0.92 + 1e-3 && (!capped || reach > 0.91), "zoom {zoom}: reach {reach}");
        }
    }

    /// A saber seen from above as a diagonal: the pivot is on it, and its vertical shows down the middle of the image.
    #[test]
    fn pivot_is_on_the_subject_in_the_middle_of_the_image() {
        let sweep = Sweep { axis: Vec3::new(0.3, 1.2, 0.8), radius: 0.6, y: [1.0, 1.4] };
        let aspect = 16.0 / 9.0;
        let seen_from = fit(&sweep, 12.0, 40.0, aspect, 0.08);
        let depth = (sweep.axis - seen_from.position).dot(seen_from.rotation * Vec3::Z);
        let subject = Subject::seen(&seen_from, aspect, [-0.7, 0.1, -0.5, 0.3], depth);
        // from (-0.1, 0.4) to (0.7, 1.2), 2 mm apart
        let top: Vec<[f32; 2]> = (0..=400).map(|i| i as f32 / 400.0).map(|t| [-0.1 + 0.8 * t, 0.4 + 0.8 * t]).collect();
        let p = pivot(&sweep, &subject, 12.0, &top);
        assert!((p.z - (p.x + 0.5)).abs() < 0.01, "on the saber: {p:?}");
        let cam = frame(&sweep, Some(&subject), 12.0, 40.0, aspect, 0.08, 1.3);
        for y in [0.0, 1.2, 3.0] {
            let c = cam.projection(aspect) * cam.view() * Vec3::new(p.x, y, p.z).extend(1.0);
            assert!((c.x / c.w).abs() < 1e-4, "y {y}: {}", c.x / c.w);
        }
        // nothing on the line the camera looks along: the nearest point of it to the axis
        let q = pivot(&sweep, &subject, 12.0, &[[5.0, 0.0]]);
        assert!((q.z - sweep.axis.z).abs() < 1e-5 && (q.x - p.x).abs() < 1e-5, "{q:?}");
    }

    /// A part 0.5 m out from a 0.1 m rest sweep, past the first window's edge: the window doubles until it holds it.
    #[test]
    fn widen_follows_a_part_out_of_the_window() {
        let rest = Sweep { axis: Vec3::new(0.0, 1.0, 0.0), radius: 0.1, y: [0.95, 1.05] };
        let part = [0.5f32, 0.8];
        let mut windows = Vec::new();
        let look = |c: Vec3, coverage: f32| {
            windows.push(coverage);
            let half = coverage * 0.5;
            let seen = |v: f32, c: f32| v.clamp(c - half, c + half);
            let top = vec![[0.0, 0.0], [seen(part[0], c.x), 0.0]];
            let front = vec![[0.0, 1.0], [seen(part[0], c.x), seen(part[1], c.y)]];
            (top, front)
        };
        let mut sweep = rest;
        let pairs = sweep.widen(&rest, look);
        assert_eq!(pairs, windows.len());
        assert!(windows.len() >= 2 && windows[windows.len() - 1] > 1.0, "{windows:?}");
        assert!((sweep.radius - 0.5).abs() < 1e-4 && (sweep.y[0] - 0.8).abs() < 1e-4 && sweep.y[1] == 1.05, "{sweep:?}");
    }

    #[test]
    fn probe_points_map_back_to_the_plane() {
        let mut rgba = vec![0u8; (PROBE_SIZE * PROBE_SIZE * 4) as usize];
        // one bright pixel at column 192, row 64: right of and above the middle
        let i = ((64 * PROBE_SIZE + 192) * 4) as usize;
        rgba[i..i + 4].copy_from_slice(&[200, 200, 200, 255]);
        let p = points(&rgba, Vec3::new(1.0, 2.0, 3.0), View::Front, 2.56);
        assert_eq!(p.len(), 1);
        assert!((p[0][0] - (1.0 + 0.645)).abs() < 1e-4 && (p[0][1] - (2.0 + 0.635)).abs() < 1e-4, "{p:?}");
    }
}
