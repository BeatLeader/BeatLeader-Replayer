use super::*;

fn labels_of(frame: SongViewFrame, beats: Vec<BeatMark>, icons: Vec<ChannelIcon>) -> Vec<HudQuad> {
    let layout = SongLayout {
        knots: frame.knots.clone(),
    };
    let camera = labels::Camera::new(view(), proj(), [SIZE, SIZE]);
    let mut out = Vec::new();
    if let Some(x) = frame.numbers_x {
        let fade = labels::Fade {
            z: [frame.knots[0].z, frame.knots[frame.knots.len() - 1].z],
            metres: frame.fade,
        };
        labels::beat_numbers(
            &mut out,
            &beats,
            &layout,
            &fade,
            x,
            frame.floor_y,
            [1024.0, 1024.0],
        );
    }
    if let Some(time) = frame.icons_at {
        labels::channel_icons(
            &mut out,
            &icons,
            &layout,
            time,
            frame.floor_y,
            &camera,
            [1024.0, 1024.0],
        );
    }
    out
}

/// (The ink's bottom left corner, the lane's forward, metres a font unit.)
fn ink(q: &HudQuad) -> (Vec3, Vec3, f32) {
    let origin = Vec3::from_slice(&q.origin[..3]);
    let v = Vec3::from_slice(&q.v[..3]);
    let unit = v.length() / 37.0;
    let forward = -v.normalize();
    (
        origin - forward * (labels::INK_BOTTOM * unit),
        forward,
        unit,
    )
}

/// Grouped by their ink's bottom line (one number each), near to far.
fn numbers(quads: &[HudQuad]) -> Vec<Vec<HudQuad>> {
    let same_line = |a: &HudQuad, b: &HudQuad| {
        let (bottom, forward, _) = ink(a);
        (ink(b).0 - bottom).dot(forward).abs() < 1e-4
    };
    let mut out: Vec<Vec<HudQuad>> = Vec::new();
    for q in quads {
        match out.last_mut() {
            Some(n) if same_line(&n[0], q) => n.push(*q),
            _ => out.push(vec![*q]),
        }
    }
    out
}

#[test]
fn beat_numbers_stand_at_their_beats() {
    let beats: Vec<BeatMark> = (0..200)
        .map(|b| BeatMark {
            time: b as f32 * 0.25,
            beat: b,
        })
        .collect();
    let slow = SongLayout {
        knots: vec![
            Knot {
                time: 0.0,
                z: 0.0,
                yaw: 0.0,
            },
            Knot {
                time: 40.0,
                z: 20.0,
                yaw: 0.0,
            },
        ],
    };
    // 0.25 s: 3.75 m on the game's layout, 1.5 then 2.5 on the track (every beat), 0.125 slowly (every bar: 0.5 m,
    // numbers 0.24 m high at least 1.6 heights apart)
    let every = |layout: &SongLayout| if layout.knots[1].time > 10.0 { 4 } else { 1 };
    for layout in [game(), track(), slow] {
        let mut f = frame(&layout, [false; LAYERS]);
        f.numbers_x = Some(-1.2);
        f.fade = [0.0, 0.0];
        let shown = numbers(&labels_of(f, beats.clone(), Vec::new()));
        let (t0, t1) = layout.window().unwrap();
        let want: Vec<&BeatMark> = beats
            .iter()
            // none at the window's very ends (faded out)
            .filter(|b| t0 < b.time && b.time < t1 && b.beat % every(&layout) == 0)
            .collect();
        assert_eq!(
            shown.iter().map(|n| n.len()).collect::<Vec<_>>(),
            want.iter()
                .map(|b| b.beat.to_string().len())
                .collect::<Vec<_>>(),
            "{layout:?}"
        );
        for (n, b) in shown.iter().zip(want) {
            let anchor = layout.position(-1.2, 0.02, b.time).unwrap();
            let (bottom, forward, unit) = ink(&n[0]);
            assert!(
                (unit * (labels::INK_BOTTOM - labels::INK_TOP) - 0.24).abs() < 1e-5,
                "beat {}: {unit} m a font unit",
                b.beat
            );
            let lift = (bottom - anchor).dot(forward);
            assert!(
                lift > 0.0 && lift < 6.0 * unit,
                "beat {}: ink {lift} m over its line",
                b.beat
            );
            let left = bottom - forward * lift;
            assert!(
                (left - anchor).length() < 1e-3,
                "beat {}: left edge {left} want {anchor}",
                b.beat
            );
        }
    }
}

#[test]
fn channel_icons_stand_over_their_columns() {
    for layout in [game(), track()] {
        let icons = vec![
            ChannelIcon {
                x: [1.5, 1.8],
                color: [1.0, 0.5, 0.0],
                rect: [512.0, 288.0, 48.0, 48.0],
            },
            ChannelIcon {
                x: [1.86, 2.16],
                color: [0.0, 0.5, 1.0],
                rect: [568.0, 288.0, 48.0, 48.0],
            },
        ];
        let (t0, t1) = layout.window().unwrap();
        let middle = (t0 + t1) * 0.5;
        let mut f = frame(&layout, [false; LAYERS]);
        f.icons_at = Some(middle);
        let quads = labels_of(f.clone(), Vec::new(), icons.clone());
        assert_eq!(quads.len(), 2);
        for (q, icon) in quads.iter().zip(&icons) {
            let origin = Vec3::from_slice(&q.origin[..3]);
            let (u, v) = (Vec3::from_slice(&q.u[..3]), Vec3::from_slice(&q.v[..3]));
            let want = layout
                .position((icon.x[0] + icon.x[1]) * 0.5, 0.02, middle)
                .unwrap();
            assert!((origin + u * 0.5 + v - want).length() < 1e-3);
        }
        f.icons_at = Some(t1 + 5.0);
        let quads = labels_of(f, Vec::new(), icons.clone());
        assert_eq!(quads.len(), 2);
        for (q, icon) in quads.iter().zip(&icons) {
            let origin = Vec3::from_slice(&q.origin[..3]);
            let (u, v) = (Vec3::from_slice(&q.u[..3]), Vec3::from_slice(&q.v[..3]));
            let bottom_middle = origin + u * 0.5 + v;
            let want = layout
                .position((icon.x[0] + icon.x[1]) * 0.5, 0.02, t1)
                .unwrap();
            assert!(
                (bottom_middle - want).length() < 1e-3,
                "icon at {bottom_middle}, want {want}"
            );
            assert_eq!(q.origin[3], 4.0);
            // the pitch is 4.6 pixels here: the fewest, 9
            assert!(
                (u.length() - 9.0 / PX_PER_M).abs() < 1e-3,
                "icon {} m wide",
                u.length()
            );
            assert_eq!(&q.color[..3], &icon.color);
        }
    }
}

#[test]
fn digits_are_the_fonts() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/assets/fonts/Teko-Bold.json"
    );
    let font: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for (d, want) in labels::DIGITS.iter().enumerate() {
        let c = font["chars"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == 48 + d)
            .unwrap();
        let got = [
            c["x"].as_f64().unwrap() as f32,
            c["y"].as_f64().unwrap() as f32,
            c["width"].as_f64().unwrap() as f32,
            c["height"].as_f64().unwrap() as f32,
            c["xadvance"].as_f64().unwrap() as f32,
        ];
        assert_eq!(&got, want, "digit {d}");
        assert_eq!(got[3], 37.0, "the ink rows are a 37 high box's");
    }
}
