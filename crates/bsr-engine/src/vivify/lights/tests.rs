use super::*;

#[test]
fn trilight_probe() {
    let (w, y, b, c) = trilight_sh(0.4, 0.4, 0.4);
    assert!((w - 0.4).abs() < 1e-6 && y.abs() < 1e-6 && b.abs() < 1e-6 && c.abs() < 1e-6);
    // ShadeSH9 for normal n: w + y n.y + b n.z^2 + c (n.x^2 - n.y^2)
    let eval = |s: f32, q: f32, g: f32, n: [f32; 3]| {
        let (w, y, b, c) = trilight_sh(s, q, g);
        w + y * n[1] + b * n[2] * n[2] + c * (n[0] * n[0] - n[1] * n[1])
    };
    let (up, side, down) = (
        eval(1.0, 0.5, 0.0, [0.0, 1.0, 0.0]),
        eval(1.0, 0.5, 0.0, [1.0, 0.0, 0.0]),
        eval(1.0, 0.5, 0.0, [0.0, -1.0, 0.0]),
    );
    assert!(up > side && side > down, "{up} {side} {down}");
    assert!(
        (eval(1.0, 0.5, 0.0, [1.0, 0.0, 0.0]) - eval(1.0, 0.5, 0.0, [0.0, 0.0, 1.0])).abs() < 1e-6
    );
    // the sphere's mean, c0 + c2 / 3 = the 24 texels' mean (S + G + 4Q) / 6
    let (s, q, g) = (0.9f32, 0.3f32, 0.1f32);
    let mean = (0..2000)
        .map(|k| -1.0 + (k as f32 + 0.5) / 1000.0)
        .map(|yy: f32| eval(s, q, g, [(1.0 - yy * yy).sqrt(), yy, 0.0]))
        .sum::<f32>()
        / 2000.0;
    assert!((mean - (s + g + 4.0 * q) / 6.0).abs() < 1e-3, "{mean}");
    // Unity's projection texel by texel: 2 x 2 texels per face at (+-0.5, +-0.5), equal weights,
    // with the cosine lobe: E / pi (n) = sum_i L_i / 24 (1 + 2 P1(d_i.n) + 5/4 P2(d_i.n))
    let mut texels: Vec<([f32; 3], f32)> = Vec::new();
    for (axis, sign) in [
        (0usize, 1.0f32),
        (0, -1.0),
        (1, 1.0),
        (1, -1.0),
        (2, 1.0),
        (2, -1.0),
    ] {
        let colour = match (axis, sign > 0.0) {
            (1, true) => s,
            (1, false) => g,
            _ => q,
        };
        for (u, v) in [(-0.5f32, -0.5f32), (-0.5, 0.5), (0.5, -0.5), (0.5, 0.5)] {
            let mut d = [0.0f32; 3];
            d[axis] = sign;
            d[(axis + 1) % 3] = u;
            d[(axis + 2) % 3] = v;
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            texels.push(([d[0] / l, d[1] / l, d[2] / l], colour));
        }
    }
    for n in [
        [0.0f32, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.48, 0.6, 0.64],
        [-0.36, -0.48, 0.8],
    ] {
        let e: f32 = texels
            .iter()
            .map(|(d, c)| {
                let x = d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
                c / 24.0 * (1.0 + 2.0 * x + 1.25 * (1.5 * x * x - 0.5))
            })
            .sum();
        assert!(
            (eval(s, q, g, n) - e).abs() < 1e-5,
            "{n:?}: {} vs {e}",
            eval(s, q, g, n)
        );
    }
}

#[test]
fn light_spans_cover() {
    let inf = f32::INFINITY;
    assert!(spans_cover(&[(0.0, 10.0), (10.0, inf)], 2.0, 30.0));
    assert!(spans_cover(&[(0.0, 5.0), (4.0, 12.0)], 1.0, 12.0));
    assert!(!spans_cover(&[(0.0, 5.0), (6.0, 12.0)], 1.0, 12.0));
    assert!(!spans_cover(&[(3.0, inf)], 2.0, 30.0));
    assert!(spans_cover(&[(-0.5, inf)], 0.0, inf));
    assert!(!spans_cover(
        &[(f32::NEG_INFINITY, inf)],
        f32::NEG_INFINITY,
        inf
    ));
    assert!(!spans_cover(&[], 0.0, 1.0));
}
