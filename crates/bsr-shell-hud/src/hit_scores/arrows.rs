use crate::tmp_text::{Glyph, TmpFont};

const ARROWS: [(u32, f64); 8] = [
    (0x2192, 0.0),
    (0x2197, 45.0),
    (0x2191, 90.0),
    (0x2196, 135.0),
    (0x2190, 180.0),
    (0x2199, 225.0),
    (0x2193, 270.0),
    (0x2198, 315.0),
];
const CELL: usize = 66;
const COLUMNS: usize = 4;
const RECT: f64 = 54.0;
const ADVANCE: f64 = 42.0;
const AXIS: f64 = 27.0;
const SHAPE: [[f64; 2]; 7] = [
    [-20.0, -4.5],
    [3.0, -4.5],
    [3.0, -15.0],
    [20.0, 0.0],
    [3.0, 15.0],
    [3.0, 4.5],
    [-20.0, 4.5],
];
pub const ARROW_BAND: (f64, f64, usize, usize) = (
    520.0,
    -372.0,
    COLUMNS * CELL,
    ARROWS.len().div_ceil(COLUMNS) * CELL,
);

/// V8's Math.hypot: scaled by the largest, Kahan-summed squares.
fn v8_hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let max = a.max(b);
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut compensation) = (0.0f64, 0.0f64);
    for value in [a, b] {
        let scaled = value / max;
        let summand = scaled * scaled - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

fn segment_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy))
        .max(0.0)
        .min(1.0);
    v8_hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy)
}

fn edges(polygon: &[[f64; 2]]) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
    let n = polygon.len();
    (0..n).map(move |i| (polygon[(i + n - 1) % n], polygon[i]))
}

fn inside(p: [f64; 2], polygon: &[[f64; 2]]) -> bool {
    let mut inside = false;
    for ([xj, yj], [xi, yi]) in edges(polygon) {
        if (yi > p[1]) != (yj > p[1]) && p[0] < ((xj - xi) * (p[1] - yi)) / (yj - yi) + xi {
            inside = !inside;
        }
    }
    inside
}

pub fn add_arrow_glyphs(font: &mut TmpFont) -> Vec<u8> {
    let gradient_scale = if font.gradient_scale == 0.0 || font.gradient_scale.is_nan() {
        6.0
    } else {
        font.gradient_scale
    };
    let spread = gradient_scale * 2.0;
    let (band_x, band_y, band_width, band_height) = ARROW_BAND;
    let mut alpha = vec![0u8; band_width * band_height];
    for (k, &(code, degrees)) in ARROWS.iter().enumerate() {
        let angle = (degrees * std::f64::consts::PI) / 180.0;
        // V8's Math.cos / sin are fdlibm's.
        let (cos, sin) = (libm::cos(angle), libm::sin(angle));
        let polygon: Vec<[f64; 2]> = SHAPE
            .iter()
            .map(|&[x, y]| [x * cos - y * sin, x * sin + y * cos])
            .collect();
        let cell_x = (k % COLUMNS) * CELL;
        let cell_y = (k / COLUMNS) * CELL;
        for y in 0..CELL {
            for x in 0..CELL {
                let p = [
                    x as f64 + 0.5 - CELL as f64 / 2.0,
                    CELL as f64 / 2.0 - (y as f64 + 0.5),
                ];
                let mut distance = f64::INFINITY;
                for (a, b) in edges(&polygon) {
                    distance = distance.min(segment_distance(p, a, b));
                }
                if !inside(p, &polygon) {
                    distance = -distance;
                }
                let value = (0.5 + distance / spread).max(0.0).min(1.0);
                alpha[(cell_y + y) * band_width + cell_x + x] = (value * 255.0 + 0.5).floor() as u8;
            }
        }
        let margin = (CELL as f64 - RECT) / 2.0;
        let glyph = Glyph {
            x: band_x + cell_x as f64 + margin,
            y: band_y + cell_y as f64 + margin,
            width: RECT,
            height: RECT,
            bearing_x: ADVANCE / 2.0 - RECT / 2.0,
            bearing_y: AXIS + RECT / 2.0,
            advance: ADVANCE,
            scale: 1.0,
        };
        font.glyphs.insert(code, glyph);
    }
    alpha
}
