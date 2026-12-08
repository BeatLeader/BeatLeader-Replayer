use super::*;

#[test]
fn cube_faces_follow_the_cube_addressing() {
    let n = 8;
    for face in 0..6 {
        let inv = cube_face_view(face, Vec3::new(3.0, -2.0, 7.0)).inverse();
        for row in 0..n {
            for col in 0..n {
                let (x, y) = (
                    (col as f32 + 0.5) / n as f32 * 2.0 - 1.0,
                    1.0 - (row as f32 + 0.5) / n as f32 * 2.0,
                );
                let d = inv.transform_vector3(Vec3::new(x, y, 1.0));
                let a = d.abs();
                let (f, sc, tc, ma) = if a.x >= a.y && a.x >= a.z {
                    if d.x > 0.0 {
                        (0, -d.z, -d.y, a.x)
                    } else {
                        (1, d.z, -d.y, a.x)
                    }
                } else if a.y >= a.z {
                    if d.y > 0.0 {
                        (2, d.x, d.z, a.y)
                    } else {
                        (3, d.x, -d.z, a.y)
                    }
                } else if d.z > 0.0 {
                    (4, d.x, -d.y, a.z)
                } else {
                    (5, -d.x, -d.y, a.z)
                };
                let (s, t) = ((sc / ma + 1.0) * 0.5, (tc / ma + 1.0) * 0.5);
                assert_eq!(f, face, "face {face} pixel {col},{row}: {d}");
                assert!(
                    (s - (col as f32 + 0.5) / n as f32).abs() < 1e-5
                        && (t - (row as f32 + 0.5) / n as f32).abs() < 1e-5,
                    "face {face} pixel {col},{row}: s {s} t {t}"
                );
            }
        }
    }
}

#[test]
fn probe_choice() {
    let b = |k: usize, c: f32, h: f32, imp: i64| {
        (
            k,
            Vec3::splat(c - h),
            Vec3::splat(c + h),
            imp,
            8.0 * h * h * h,
        )
    };
    let live = [
        b(0, 0.0, 250.0, 32767),
        b(1, 0.0, 50.0, 32767),
        b(2, 100.0, 20.0, 1),
    ];
    assert_eq!(
        pick_probe(Vec3::ZERO, &live),
        Some(1),
        "nested, equal importance: the inner box"
    );
    assert_eq!(
        pick_probe(Vec3::splat(100.0), &live),
        Some(0),
        "the higher importance wins over a smaller box"
    );
    assert_eq!(pick_probe(Vec3::splat(240.0), &live), Some(0));
    assert_eq!(
        pick_probe(Vec3::splat(300.0), &live),
        None,
        "outside every box: the default reflection"
    );
    assert_eq!(
        pick_probe(Vec3::splat(100.0), &[b(2, 100.0, 20.0, 1)]),
        Some(2)
    );
}
