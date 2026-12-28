//! The TrailRenderer port against a Unity probe run (TrailRenderer.BakeMesh per frame):
//! `trailcmp <probe.jsonl> [--only name] [--verbose] [--frame n]`. The probe runs in batch mode
//! without rendering, so points expire only in the moved-transform job.

use bsr_particles::line::{
    self, Alignment, LineGradient, LineInput, LineMesh, LineParams, TextureMode,
};
use bsr_particles::trail_renderer::{TrailParams, TrailState};
use bsr_particles::{Curve, CurveKey};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde_json::Value;

fn v3(v: &Value) -> Vec3 {
    Vec3::new(
        v[0].as_f64().unwrap() as f32,
        v[1].as_f64().unwrap() as f32,
        v[2].as_f64().unwrap() as f32,
    )
}

fn quat(v: &Value) -> Quat {
    let f = |i: usize| v[i].as_f64().unwrap() as f32;
    Quat::from_xyzw(f(0), f(1), f(2), f(3))
}

fn curve(keys: &[(f64, f64, f64, f64)]) -> Curve {
    Curve {
        keys: keys
            .iter()
            .map(|&(time, value, i, o)| CurveKey {
                time,
                value,
                in_slope: Some(i),
                out_slope: Some(o),
            })
            .collect(),
    }
}

fn gradient(fixed: bool, keys: &[(f32, Vec3)]) -> LineGradient {
    LineGradient {
        color: keys
            .iter()
            .map(|&(t, c)| ((t * 65535.0).round(), c))
            .collect(),
        alpha: vec![(0.0, 1.0), (65535.0, 0.25)],
        fixed,
    }
}

struct Scenario {
    name: &'static str,
    params: TrailParams,
    emitting: fn(f32) -> bool,
}

fn scenarios() -> Vec<Scenario> {
    let constant = curve(&[(0.0, 1.0, 0.0, 0.0), (1.0, 1.0, 0.0, 0.0)]);
    let ramp = curve(&[
        (0.0, 0.0, 0.0, 0.0),
        (0.5, 1.0, 0.0, 0.0),
        (1.0, 0.2, 0.0, 0.0),
    ]);
    let c8169 = curve(&[
        (0.0, 0.0, 14.469136, 14.469136),
        (0.081912994, 1.0, 0.0, 0.0),
        (0.8395996, 0.5396805, -0.6001023, -0.6001023),
        (1.0, 0.0, -5.647391, -5.647391),
    ]);
    let (red, green, blue) = (Vec3::X, Vec3::Y, Vec3::Z);
    let rb = gradient(false, &[(0.0, red), (1.0, blue)]);
    let sharp = gradient(false, &[(0.0, red), (0.3, green), (1.0, blue)]);
    let fixed = gradient(true, &[(0.0, red), (0.3, green), (1.0, blue)]);
    let white = LineGradient::default();
    let one = Vec2::ONE;
    use Alignment::*;
    use TextureMode::*;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        &str,
        f32,
        f32,
        &Curve,
        f32,
        Alignment,
        TextureMode,
        Vec2,
        u32,
        u32,
        &LineGradient,
    )> = vec![
        (
            "basic", 0.5, 0.1, &constant, 0.1, View, Stretch, one, 0, 0, &rb,
        ),
        (
            "accel",
            0.5,
            0.2,
            &ramp,
            0.05,
            View,
            Tile,
            Vec2::new(2.0, 1.0),
            0,
            0,
            &sharp,
        ),
        (
            "circle", 0.6, 0.1, &ramp, 0.05, View, Stretch, one, 0, 0, &sharp,
        ),
        (
            "scale", 0.5, 0.1, &constant, 0.1, View, Stretch, one, 0, 0, &rb,
        ),
        (
            "tz", 0.4, 0.1, &ramp, 0.02, TransformZ, Stretch, one, 0, 0, &sharp,
        ),
        (
            "caps", 0.6, 0.1, &constant, 0.1, View, Stretch, one, 5, 2, &rb,
        ),
        (
            "caps5", 0.6, 0.1, &ramp, 0.05, View, Tile, one, 0, 5, &sharp,
        ),
        (
            "dist",
            0.6,
            0.1,
            &ramp,
            0.05,
            View,
            DistributePerSegment,
            one,
            0,
            0,
            &sharp,
        ),
        (
            "rep",
            0.6,
            0.1,
            &ramp,
            0.05,
            View,
            RepeatPerSegment,
            Vec2::new(0.5, 1.0),
            0,
            0,
            &sharp,
        ),
        (
            "static",
            0.6,
            0.1,
            &ramp,
            0.05,
            View,
            Static,
            Vec2::new(1.5, 2.0),
            0,
            0,
            &sharp,
        ),
        (
            "mvd0", 0.6, 0.1, &ramp, 0.0, View, Stretch, one, 0, 0, &sharp,
        ),
        (
            "stop", 0.5, 0.1, &ramp, 0.1, View, Stretch, one, 0, 0, &sharp,
        ),
        (
            "fixed", 0.6, 0.1, &constant, 0.05, View, Stretch, one, 0, 0, &fixed,
        ),
        (
            "emit", 0.6, 0.1, &constant, 0.05, View, Stretch, one, 0, 0, &sharp,
        ),
        (
            "slow", 0.5, 0.1, &constant, 0.1, View, Stretch, one, 0, 0, &rb,
        ),
        (
            "s8169", 0.1, 0.03, &c8169, 0.001, View, Static, one, 0, 0, &white,
        ),
    ];
    rows.into_iter()
        .map(
            |(
                name,
                time,
                width,
                c,
                mvd,
                alignment,
                texture_mode,
                texture_scale,
                corners,
                caps,
                g,
            )| Scenario {
                name,
                params: TrailParams {
                    time,
                    min_vertex_distance: mvd,
                    emitting: true,
                    apply_active_color_space: true,
                    line: LineParams {
                        width_multiplier: width,
                        width: c.clone(),
                        color: g.clone(),
                        corner_vertices: corners,
                        cap_vertices: caps,
                        alignment,
                        texture_mode,
                        texture_scale,
                    },
                },
                emitting: if name == "emit" {
                    |t| !(0.2..0.4).contains(&t)
                } else {
                    |_| true
                },
            },
        )
        .collect()
}

#[derive(Default)]
struct Worst {
    pos: f32,
    color: i32,
    uv: f32,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("probe.jsonl");
    let only = args
        .iter()
        .position(|a| a == "--only")
        .map(|i| args[i + 1].clone());
    let verbose = args.iter().any(|a| a == "--verbose");
    let show: Option<i64> = args
        .iter()
        .position(|a| a == "--frame")
        .map(|i| args[i + 1].parse().unwrap());
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let linear = header["colorSpace"] == "Linear";
    let cam = Mat4::from_rotation_translation(
        quat(&header["camera"]["rot"]),
        v3(&header["camera"]["pos"]),
    );
    let world_to_camera = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * cam.inverse();
    let rows: Vec<Value> = lines.map(|l| serde_json::from_str(l).unwrap()).collect();
    for sc in scenarios() {
        if only.as_deref().is_some_and(|o| o != sc.name) {
            continue;
        }
        let rs: Vec<&Value> = rows.iter().filter(|r| r["s"] == sc.name).collect();
        let mut state = TrailState::default();
        let (mut points, mut widths, mut mesh) = (Vec::new(), Vec::new(), LineMesh::default());
        let mut prev: Option<(Vec3, Quat)> = None;
        let (mut ok, mut bad) = (0, 0);
        let mut worst = Worst::default();
        let mut job_time = 0.0f32;
        let mut job_t = 0.0f32;
        for r in &rs {
            let pos = v3(&r["pos"]);
            let rot = quat(&r["rot"]);
            let emitting = (sc.emitting)(job_t);
            if job_time == 0.0 {
                job_time = r["time"].as_f64().unwrap() as f32 - r["dt"].as_f64().unwrap() as f32;
            }
            match prev {
                None => state.place(pos),
                Some(p) if p != (pos, rot) => state.moved(&sc.params, job_time, pos, emitting),
                Some(_) => {}
            }
            prev = Some((pos, rot));
            let now = r["time"].as_f64().unwrap() as f32;
            let (to_line, from_line) = match sc.params.line.alignment {
                Alignment::View => (world_to_camera, world_to_camera.inverse()),
                // BakeMesh(useTransform: false) builds with an identity trail matrix
                Alignment::TransformZ => line::transform_z_frame(Mat4::IDENTITY),
            };
            mesh.vertices.clear();
            mesh.indices.clear();
            if state
                .line_points(now, sc.params.time, pos, emitting, &mut points, &mut widths)
                .is_some()
            {
                let input = LineInput {
                    points: &points,
                    widths: &widths,
                    to_line,
                    from_line,
                    static_offset: 0.0,
                    linear: linear && sc.params.apply_active_color_space,
                };
                line::build(&sc.params.line, &input, &mut mesh);
            }
            let verts = r["verts"].as_array().unwrap();
            let indices: Vec<u32> = r["indices"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap() as u32)
                .collect();
            if show == r["frame"].as_i64() {
                for (k, v) in mesh.vertices.iter().enumerate() {
                    println!("    ours  {k:2} {:?} {:?} {:?}", v.position, v.color, v.uv);
                }
                for k in 0..verts.len() {
                    println!(
                        "    unity {k:2} {} {} {}",
                        verts[k], r["colors"][k], r["uv"][k]
                    );
                }
                println!(
                    "    ours  idx {:?}\n    unity idx {:?}",
                    mesh.indices, indices
                );
            }
            let mut frame_ok = verts.len() == mesh.vertices.len() && indices == mesh.indices;
            let mut fw = Worst::default();
            if verts.len() == mesh.vertices.len() {
                for (k, v) in mesh.vertices.iter().enumerate() {
                    let up = v3(&verts[k]);
                    fw.pos = fw.pos.max((up - v.position).abs().max_element());
                    let c = &r["colors"][k];
                    for ch in 0..4 {
                        let ub = (c[ch].as_f64().unwrap() * 255.0).round() as i32;
                        fw.color = fw.color.max((ub - v.color[ch] as i32).abs());
                    }
                    let uv = &r["uv"][k];
                    let uu = Vec2::new(
                        uv[0].as_f64().unwrap() as f32,
                        uv[1].as_f64().unwrap() as f32,
                    );
                    fw.uv = fw.uv.max((uu - v.uv).abs().max_element());
                }
                if fw.pos > 1e-4 || fw.color > 0 || fw.uv > 1e-4 {
                    frame_ok = false;
                }
            }
            worst.pos = worst.pos.max(fw.pos);
            worst.color = worst.color.max(fw.color);
            worst.uv = worst.uv.max(fw.uv);
            if frame_ok {
                ok += 1;
            } else {
                if bad == 0 || verbose {
                    println!(
                        "  {} frame {}: verts {} vs {} (points {} vs {}), indices {}, pos {:.2e} color {} uv {:.2e}",
                        sc.name,
                        r["frame"],
                        mesh.vertices.len(),
                        verts.len(),
                        points.len().saturating_sub(1),
                        r["points"].as_array().unwrap().len(),
                        if indices == mesh.indices { "same" } else { "differ" },
                        fw.pos,
                        fw.color,
                        fw.uv
                    );
                }
                bad += 1;
            }
            job_time = now;
            job_t = r["t"].as_f64().unwrap() as f32;
        }
        println!(
            "{:8} {ok:3} ok {bad:3} bad   worst pos {:.2e} color {} uv {:.2e}",
            sc.name, worst.pos, worst.color, worst.uv
        );
    }
}
