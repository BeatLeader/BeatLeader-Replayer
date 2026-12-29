use bsr_game::replay::Tracked;
use bsr_game::Level;
use glam::{Mat4, Vec3};

pub(super) const TRAIL_ROWS: usize = 120;

pub(super) const TRAIL_COLUMNS: usize = 2;

#[derive(Clone, Copy)]
pub(super) struct TrailNode {
    pub(super) position: Vec3,
    pub(super) forward: Vec3,
    pub(super) td: f32,
}

impl TrailNode {
    pub(super) fn add(self, o: TrailNode) -> TrailNode {
        TrailNode {
            position: self.position + o.position,
            forward: self.forward + o.forward,
            td: self.td + o.td,
        }
    }
    pub(super) fn sub(self, o: TrailNode) -> TrailNode {
        TrailNode {
            position: self.position - o.position,
            forward: self.forward - o.forward,
            td: self.td - o.td,
        }
    }
    pub(super) fn mul(self, k: f32) -> TrailNode {
        TrailNode {
            position: self.position * k,
            forward: self.forward * k,
            td: self.td * k,
        }
    }
}

/// The web player's styled trail, seek-pure: a node per replay frame whose tip moved over 1e-4 m
/// (L1), quadratic segments between the midpoints of the last three nodes, 121 rows.
pub fn styled_trail(
    out: &mut Vec<bsr_engine::overlay::TrailVertex>,
    level: &Level,
    which: Tracked,
    now: f32,
    current: bsr_game::replay::Pose,
    player: Option<Mat4>,
    length_frames: f32,
    blade_length: f32,
) {
    let duration = (length_frames / 60.0).clamp(1.0 / 60.0, 200.0 / 60.0);
    let track = &level.replay;
    let view = &level.view;
    let blade = Vec3::Z * blade_length;
    let world = |p: bsr_game::replay::Pose| {
        let (h, t) = (p.position, p.position + p.rotation * blade);
        match player {
            Some(m) => (m.transform_point3(h), m.transform_point3(t)),
            None => (h, t),
        }
    };
    let first = track.lower_bound(now - duration - 0.05);
    let last = track.lower_bound(now);
    let mut ticks: Vec<(f32, Vec3, Vec3)> = Vec::with_capacity(last.saturating_sub(first) + 1);
    for k in first..last {
        let t = track.times[k];
        if let Some(p) = view.saber_pose(track, t, which) {
            let (h, tip) = world(p);
            ticks.push((t, h, tip));
        }
    }
    let (h, tip) = world(current);
    ticks.push((now, h, tip));
    let mut nodes: Vec<(f32, TrailNode)> = Vec::with_capacity(ticks.len());
    let mut prev_tip: Option<Vec3> = first
        .checked_sub(1)
        .and_then(|k| view.saber_pose(track, track.times[k], which))
        .map(|p| world(p).1);
    for (t, hilt, tip) in ticks {
        let base = prev_tip.unwrap_or(Vec3::ZERO);
        let moved = (base - tip).abs();
        if moved.x + moved.y + moved.z < 0.0001 {
            continue;
        }
        // the plane of (previous tip, tip, hilt) as three.js makes it: (hilt - tip) x (previous tip
        // - tip)
        let normal = (hilt - tip).cross(base - tip).normalize_or_zero();
        prev_tip = Some(tip);
        nodes.push((
            t,
            TrailNode {
                position: hilt,
                forward: tip - hilt,
                td: normal.z.abs(),
            },
        ));
    }
    if nodes.len() < 3 {
        return;
    }
    let half = |a: TrailNode, b: TrailNode| a.add(b).mul(0.5);
    let mut curved: Vec<(TrailNode, TrailNode, TrailNode, TrailNode)> = Vec::new();
    for w in nodes.windows(3) {
        let (a, b, c) = (w[0].1, w[1].1, w[2].1);
        if w[1].0 < now - duration {
            continue;
        }
        let p00 = half(a, b);
        let p01 = b;
        let p02 = half(b, c);
        curved.push((p00, p01, p01.sub(p00), p02.sub(p01)));
    }
    if curved.is_empty() {
        return;
    }
    let (la, lb) = (nodes[nodes.len() - 2].1, nodes[nodes.len() - 1].1);
    let linear_from = half(la, lb);
    let linear_amp = lb.sub(linear_from);
    let normalized = |mut n: TrailNode| {
        n.forward = n.forward.normalize_or_zero();
        n
    };
    let linear_share = 0.5 / (0.5 + curved.len() as f32);
    let splines_share = curved.len() as f32 / (0.5 + curved.len() as f32);
    let mut rows = Vec::with_capacity(TRAIL_ROWS + 1);
    for i in 0..=TRAIL_ROWS {
        let t = i as f32 / TRAIL_ROWS as f32;
        if t <= linear_share {
            let local = 1.0 - t / linear_share;
            rows.push(normalized(linear_from.add(linear_amp.mul(local))));
        } else {
            let local = 1.0 - (t - linear_share) / splines_share;
            let per = 1.0 / curved.len() as f32;
            let k = ((local / per).floor().max(0.0) as usize).min(curved.len() - 1);
            let st = (local - per * k as f32) / per;
            let (p00, p01, v00, v01) = curved[k];
            let p10 = p00.add(v00.mul(st));
            let p11 = p01.add(v01.mul(st));
            rows.push(normalized(p10.add(p11.sub(p10).mul(st))));
        }
    }
    let vertex = |n: TrailNode, u: f32, v: f32| bsr_engine::overlay::TrailVertex {
        position: n.position.to_array(),
        data: [n.forward.x, n.forward.y, n.forward.z, n.td],
        uv: [u, v],
    };
    for r in 0..TRAIL_ROWS {
        let (cur, next) = (rows[r], rows[r + 1]);
        let v = 1.0 - r as f32 / TRAIL_ROWS as f32;
        let nv = v - 1.0 / TRAIL_ROWS as f32;
        for c in 0..TRAIL_COLUMNS {
            let h = c as f32 / TRAIL_COLUMNS as f32;
            let nh = h + 1.0 / TRAIL_COLUMNS as f32;
            out.extend_from_slice(&[
                vertex(cur, nh, v),
                vertex(next, h, nv),
                vertex(cur, h, v),
                vertex(cur, nh, v),
                vertex(next, nh, nv),
                vertex(next, h, nv),
            ]);
        }
    }
}
