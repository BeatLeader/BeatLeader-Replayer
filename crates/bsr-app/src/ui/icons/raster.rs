use super::svg::{Element, Paint};

const SUBSAMPLES: usize = 4;

fn seg_dist2(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 {
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (apx - t * abx, apy - t * aby);
    dx * dx + dy * dy
}

/// The nonzero winding number of `p` around the element's subpaths (each closed for the fill, as SVG fills).
fn winding(p: [f32; 2], subpaths: &[Vec<[f32; 2]>]) -> i32 {
    let mut w = 0;
    for sp in subpaths {
        let n = sp.len();
        for i in 0..n {
            let a = sp[i];
            let b = sp[(i + 1) % n];
            if a[1] <= p[1] {
                if b[1] > p[1]
                    && (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]) > 0.0
                {
                    w += 1;
                }
            } else if b[1] <= p[1]
                && (b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1]) < 0.0
            {
                w -= 1;
            }
        }
    }
    w
}

pub(super) fn rasterize(elements: &[Element], px: usize) -> Vec<u8> {
    let scale = 24.0 / px as f32;
    let mut out = vec![0u8; px * px];
    for y in 0..px {
        for x in 0..px {
            let mut covered = 0;
            for sy in 0..SUBSAMPLES {
                for sx in 0..SUBSAMPLES {
                    let p = [
                        (x as f32 + (sx as f32 + 0.5) / SUBSAMPLES as f32) * scale,
                        (y as f32 + (sy as f32 + 0.5) / SUBSAMPLES as f32) * scale,
                    ];
                    let hit = elements.iter().any(|e| match e.paint {
                        Paint::Fill { even_odd } => {
                            let w = winding(p, &e.subpaths);
                            if even_odd {
                                w & 1 != 0
                            } else {
                                w != 0
                            }
                        }
                        Paint::Stroke(w) => {
                            let r2 = (w / 2.0) * (w / 2.0);
                            e.subpaths.iter().any(|sp| {
                                sp.windows(2).any(|s| seg_dist2(p, s[0], s[1]) <= r2)
                                    || (sp.len() == 1 && seg_dist2(p, sp[0], sp[0]) <= r2)
                            })
                        }
                    });
                    covered += hit as usize;
                }
            }
            out[y * px + x] =
                ((covered * 255 + SUBSAMPLES * SUBSAMPLES / 2) / (SUBSAMPLES * SUBSAMPLES)) as u8;
        }
    }
    out
}
