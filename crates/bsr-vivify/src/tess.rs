//! Direct3D 11's fixed-function tessellator for the triangle domain, from the Direct3D 11.3 Functional Specification
//! (chapter 11): the tests' reference here, and the same algorithm in WGSL ([`WGSL`]) for the tessellation pre-pass.
//!
//! - Factors (11.7.11): an edge factor <= 0 or NaN culls the patch; factors clamp to the HS MaxTessFactor, then to the
//!   partitioning's range (integer / pow2 [1, 64] rounded up, fractional_odd [1, 63], fractional_even [2, 64]) in
//!   16-bit fixed point. An inside factor of one segment with an edge above one is raised to the smallest with an
//!   interior (integer 2, odd 1 + 2^-16).
//! - Segments: fractional n - 2 segments of 1/f and two short ones of (1 - (n - 2)/f) / 2, mirrored about the edge's
//!   centre; which vertex splits follows the "ruler function" (11.7.4 / 11.7.5). Positions are quantized to 1/65536
//!   from each corner and mirrored as 1 - x (11.7.13).
//! - The triangle: concentric rings tessellated by the inside factor (ring r's corners at min(u, v, w) = 2/3 t_r), and
//!   a frame stitching each edge's partition to the outer ring (merged by position, the outer side first on ties).
//!   Order: frame sides 0, 1, 2, each ring inward, the centre last. Corner 0 = u, 1 = v, 2 = w; edge factor 0 is the
//!   U == 0 edge (corners 1-2), 1 V == 0 (2-0), 2 W == 0 (0-1).
//! - The leading vertex (what a geometry program reading only its first input vertex sees) is implementation-defined:
//!   the triangle's inner-ring point, measured against the game on NVIDIA D3D11; the centre triangle and an
//!   untessellated patch rotate the same way (their last point first).

pub const PART_INTEGER: u32 = 1;
pub const PART_POW2: u32 = 2;
pub const PART_ODD: u32 = 3;
pub const PART_EVEN: u32 = 4;

fn q16(x: f32) -> f32 {
    (x * 65536.0).round() / 65536.0
}

/// A factor clamped to MaxTessFactor and the partitioning's range, in fixed point, and its segment count.
pub fn factor(f: f32, mode: u32, max: f32) -> (f32, u32) {
    let f = f.min(max);
    match mode {
        PART_ODD => {
            let f = q16(f.clamp(1.0, 63.0));
            let n = if f <= 1.0 { 1 } else { 2 * ((f - 1.0) / 2.0).ceil() as u32 + 1 };
            (f, n)
        }
        PART_EVEN => {
            let f = q16(f.clamp(2.0, 64.0));
            (f, 2 * (f / 2.0).ceil() as u32)
        }
        _ => {
            let f = f.clamp(1.0, 64.0).ceil();
            (f, f as u32)
        }
    }
}

/// The n + 1 points of an edge partitioned into n segments at factor f (see the module docs).
pub fn partition(f: f32, n: u32, mode: u32) -> Vec<f32> {
    let n = n as usize;
    let mut p = vec![0.0f32; n + 1];
    p[n] = 1.0;
    if n <= 1 {
        return p;
    }
    let half = n / 2;
    if mode == PART_INTEGER || mode == PART_POW2 {
        for k in 1..=half {
            p[k] = q16(k as f32 / n as f32);
        }
    } else {
        let l = 1.0 / f;
        let s = (1.0 - (n - 2) as f32 * l) / 2.0;
        // the short segment (ruler function): m vertices before the split, q = 2 (m - E) + 1, E the largest power of
        // two <= m (fractional odd at one segment: the corner)
        let m = if n % 2 == 0 { n / 2 - 1 } else { (n - 3) / 2 };
        let q = if m == 0 { 0 } else { 2 * (m - (1usize << (usize::BITS - 1 - m.leading_zeros()))) + 1 };
        let mut x = 0.0f32;
        for k in 1..=half {
            x += if k - 1 == q { s } else { l };
            p[k] = q16(x);
        }
    }
    if n % 2 == 0 {
        p[half] = 0.5;
    }
    for k in 0..n - half {
        p[n - k] = 1.0 - p[k];
    }
    p
}

/// A triangle patch's processed factors: the edges' and the inside's partitions.
#[derive(Debug, Clone)]
pub struct TriPattern {
    pub edges: [Vec<f32>; 3],
    pub inside: Vec<f32>,
}

impl TriPattern {
    /// None: culled.
    pub fn new(edges: [f32; 3], inside: f32, mode: u32, max: f32) -> Option<TriPattern> {
        if edges.iter().any(|e| e.is_nan() || *e <= 0.0) {
            return None;
        }
        let e: Vec<(f32, u32)> = edges.iter().map(|&f| factor(f, mode, max)).collect();
        let mut i = factor(if inside.is_nan() { 0.0 } else { inside }, mode, max);
        if i.1 == 1 && e.iter().any(|x| x.1 > 1) {
            i = if mode == PART_ODD { factor(1.0 + 1.0 / 65536.0, mode, 64.0) } else { (2.0, 2) };
        }
        Some(TriPattern { edges: [partition(e[0].0, e[0].1, mode), partition(e[1].0, e[1].1, mode), partition(e[2].0, e[2].1, mode)], inside: partition(i.0, i.1, mode) })
    }

    fn ni(&self) -> usize {
        self.inside.len() - 1
    }

    fn single(&self) -> bool {
        self.ni() == 1 && self.edges.iter().all(|e| e.len() == 2)
    }

    /// The patch edge partition along side `side` (corner `side` to the next).
    fn edge(&self, side: usize) -> &[f32] {
        &self.edges[[2, 0, 1][side]]
    }

    /// Segments of ring r's side (ring 0: the patch edge).
    fn segs(&self, r: usize, side: usize) -> usize {
        if r == 0 {
            self.edge(side).len() - 1
        } else {
            self.ni() - 2 * r
        }
    }

    /// Point j of ring r's side.
    fn point(&self, r: usize, side: usize, j: usize) -> [f32; 3] {
        const C: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let (a, b) = (C[side], C[(side + 1) % 3]);
        if r == 0 {
            return uvw(a, b, self.edge(side)[j], 0.0);
        }
        let t = &self.inside;
        let tr = t[r];
        let span = t[self.ni() - r] - tr;
        let x = if span > 0.0 { (t[r + j] - tr) / span } else { 0.0 };
        uvw(a, b, x, 2.0 / 3.0 * tr)
    }

    /// Point j of ring r's side as a fraction (numerator, denominator) of fixed-point values: the stitch compares
    /// cross products, correctly rounded on the CPU and the GPU alike (a division is not).
    fn frac(&self, r: usize, side: usize, j: usize) -> (f32, f32) {
        if r == 0 {
            return (self.edge(side)[j], 1.0);
        }
        let t = &self.inside;
        (t[r + j] - t[r], t[self.ni() - r] - t[r])
    }

    /// The stitch's choice: the outer side's next point comes first (or ties).
    fn outer_first(&self, r: usize, side: usize, i: usize, j: usize) -> bool {
        let (a, b) = (self.frac(r, side, i + 1), self.frac(r + 1, side, j + 1));
        a.0 * b.1 <= b.0 * a.1
    }

    /// The triangles' domain points (u, v, w per corner) in generation order.
    pub fn triangles(&self) -> Vec<[[f32; 3]; 3]> {
        let mut out = Vec::new();
        if self.single() {
            out.push([[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
            return out;
        }
        let rings = self.ni() / 2;
        for r in 0..rings {
            for side in 0..3 {
                let (a, b) = (self.segs(r, side), self.segs(r + 1, side));
                let (mut i, mut j) = (0, 0);
                while i < a || j < b {
                    let outer = if i == a {
                        false
                    } else if j == b {
                        true
                    } else {
                        self.outer_first(r, side, i, j)
                    };
                    if outer {
                        out.push([self.point(r + 1, side, j), self.point(r, side, i), self.point(r, side, i + 1)]);
                        i += 1;
                    } else {
                        out.push([self.point(r + 1, side, j), self.point(r, side, i), self.point(r + 1, side, j + 1)]);
                        j += 1;
                    }
                }
            }
        }
        if self.ni() % 2 == 1 {
            out.push([self.point(rings, 2, 0), self.point(rings, 0, 0), self.point(rings, 1, 0)]);
        }
        out
    }

    /// [`Self::triangles`]' length in closed form, as the pre-pass's `count` computes it.
    pub fn count(&self) -> usize {
        if self.single() {
            return 1;
        }
        let rings = self.ni() / 2;
        let mut n = 0;
        for r in 0..rings {
            for side in 0..3 {
                n += self.segs(r, side) + self.segs(r + 1, side);
            }
        }
        n + self.ni() % 2
    }
}

/// A point between corners a and b at x along the side, inset so that min(u, v, w) = s; w from the fixed-point u and v.
fn uvw(a: [f32; 3], b: [f32; 3], x: f32, s: f32) -> [f32; 3] {
    let k = 1.0 - 3.0 * s;
    let mut p = [0.0f32; 3];
    for c in 0..3 {
        p[c] = s + k * (a[c] * (1.0 - x) + b[c] * x);
    }
    let (u, v) = (q16(p[0]), q16(p[1]));
    [u, v, q16(1.0 - u - v).max(0.0)]
}

/// The same tessellator in WGSL: `ts_setup(edges, inside, mode, max)` (false: culled), `ts_count()`, and `ts_run()`
/// calling the including module's `ts_triangle(a, b, c)` per triangle (domain points as vec3 u, v, w). Its text is
/// part of the converted programs: keep it byte for byte unless the output is meant to change.
pub const WGSL: &str = r#"
// (Vivify 14) Direct3D 11's tessellator, triangle domain (bsr_vivify::tess)
var<private> ts_p: array<f32, 260>;
var<private> ts_n: array<u32, 4>;
fn ts_q(x: f32) -> f32 {
    return round(x * 65536.0f) / 65536.0f;
}
// the factor's fixed-point value (x) and segments (y, as f32)
fn ts_factor(f0: f32, mode: u32, mx: f32) -> vec2<f32> {
    let f1 = min(f0, mx);
    if (mode == 3u) {
        let f = ts_q(clamp(f1, 1.0f, 63.0f));
        if (f <= 1.0f) {
            return vec2<f32>(f, 1.0f);
        }
        return vec2<f32>(f, 2.0f * ceil((f - 1.0f) / 2.0f) + 1.0f);
    }
    if (mode == 4u) {
        let f = ts_q(clamp(f1, 2.0f, 64.0f));
        return vec2<f32>(f, 2.0f * ceil(f / 2.0f));
    }
    let f = ceil(clamp(f1, 1.0f, 64.0f));
    return vec2<f32>(f, f);
}
// partition k (0..2 the edges, 3 the inside) at ts_p[k * 65 ..]
fn ts_fill(k: u32, f: f32, n: u32, mode: u32) {
    let o = k * 65u;
    ts_n[k] = n;
    ts_p[o] = 0.0f;
    ts_p[o + n] = 1.0f;
    if (n <= 1u) {
        return;
    }
    let half = n / 2u;
    if (mode == 1u || mode == 2u) {
        for (var i = 1u; i <= half; i = i + 1u) {
            ts_p[o + i] = ts_q(f32(i) / f32(n));
        }
    } else {
        let l = 1.0f / f;
        let s = (1.0f - f32(n - 2u) * l) / 2.0f;
        var m = (n - 3u) / 2u;
        if (n % 2u == 0u) {
            m = n / 2u - 1u;
        }
        var q = 0u;
        if (m > 0u) {
            q = 2u * (m - (1u << firstLeadingBit(m))) + 1u;
        }
        var x = 0.0f;
        for (var i = 1u; i <= half; i = i + 1u) {
            if (i - 1u == q) {
                x = x + s;
            } else {
                x = x + l;
            }
            ts_p[o + i] = ts_q(x);
        }
    }
    if (n % 2u == 0u) {
        ts_p[o + half] = 0.5f;
    }
    for (var i = 0u; i < n - half; i = i + 1u) {
        ts_p[o + n - i] = 1.0f - ts_p[o + i];
    }
}
fn ts_setup(e: vec3<f32>, inside: f32, mode: u32, mx: f32) -> bool {
    if (!(e.x > 0.0f) || !(e.y > 0.0f) || !(e.z > 0.0f)) {
        return false;
    }
    let f0 = ts_factor(e.x, mode, mx);
    let f1 = ts_factor(e.y, mode, mx);
    let f2 = ts_factor(e.z, mode, mx);
    var fi = ts_factor(select(inside, 0.0f, inside != inside), mode, mx);
    if (fi.y == 1.0f && max(f0.y, max(f1.y, f2.y)) > 1.0f) {
        if (mode == 3u) {
            fi = ts_factor(1.0f + 1.0f / 65536.0f, mode, 64.0f);
        } else {
            fi = vec2<f32>(2.0f, 2.0f);
        }
    }
    ts_fill(0u, f0.x, u32(f0.y), mode);
    ts_fill(1u, f1.x, u32(f1.y), mode);
    ts_fill(2u, f2.x, u32(f2.y), mode);
    ts_fill(3u, fi.x, u32(fi.y), mode);
    return true;
}
fn ts_single() -> bool {
    return ts_n[3] == 1u && ts_n[0] == 1u && ts_n[1] == 1u && ts_n[2] == 1u;
}
fn ts_edge(side: u32) -> u32 {
    return (side + 2u) % 3u;
}
fn ts_segs(r: u32, side: u32) -> u32 {
    if (r == 0u) {
        return ts_n[ts_edge(side)];
    }
    return ts_n[3] - 2u * r;
}
fn ts_corner(c: u32) -> vec3<f32> {
    return vec3<f32>(select(0.0f, 1.0f, c == 0u), select(0.0f, 1.0f, c == 1u), select(0.0f, 1.0f, c == 2u));
}
fn ts_param(r: u32, side: u32, j: u32) -> f32 {
    if (r == 0u) {
        return ts_p[ts_edge(side) * 65u + j];
    }
    let tr = ts_p[195u + r];
    let span = ts_p[195u + ts_n[3] - r] - tr;
    if (span > 0.0f) {
        return (ts_p[195u + r + j] - tr) / span;
    }
    return 0.0f;
}
// point j of ring r's side as a fraction (numerator, denominator) of the side: the stitch compares cross products
// (correctly rounded on the CPU and the GPU alike; a division is not)
fn ts_frac(r: u32, side: u32, j: u32) -> vec2<f32> {
    if (r == 0u) {
        return vec2<f32>(ts_p[ts_edge(side) * 65u + j], 1.0f);
    }
    let tr = ts_p[195u + r];
    return vec2<f32>(ts_p[195u + r + j] - tr, ts_p[195u + ts_n[3] - r] - tr);
}
fn ts_point(r: u32, side: u32, j: u32) -> vec3<f32> {
    let x = ts_param(r, side, j);
    var s = 0.0f;
    if (r > 0u) {
        s = 2.0f / 3.0f * ts_p[195u + r];
    }
    let p = vec3<f32>(s) + (1.0f - 3.0f * s) * (ts_corner(side) * (1.0f - x) + ts_corner((side + 1u) % 3u) * x);
    let u = ts_q(p.x);
    let v = ts_q(p.y);
    return vec3<f32>(u, v, max(ts_q(1.0f - u - v), 0.0f));
}
fn ts_count() -> u32 {
    if (ts_single()) {
        return 1u;
    }
    let rings = ts_n[3] / 2u;
    var n = 0u;
    for (var r = 0u; r < rings; r = r + 1u) {
        for (var side = 0u; side < 3u; side = side + 1u) {
            n = n + ts_segs(r, side) + ts_segs(r + 1u, side);
        }
    }
    return n + ts_n[3] % 2u;
}
fn ts_run() {
    // (each triangle led by its inner-ring point: the game's leading vertex, bsr_vivify::tess)
    if (ts_single()) {
        ts_triangle(vec3<f32>(0.0f, 0.0f, 1.0f), vec3<f32>(1.0f, 0.0f, 0.0f), vec3<f32>(0.0f, 1.0f, 0.0f));
        return;
    }
    let rings = ts_n[3] / 2u;
    for (var r = 0u; r < rings; r = r + 1u) {
        for (var side = 0u; side < 3u; side = side + 1u) {
            let a = ts_segs(r, side);
            let b = ts_segs(r + 1u, side);
            var i = 0u;
            var j = 0u;
            loop {
                if (i >= a && j >= b) {
                    break;
                }
                var outer = true;
                if (i == a) {
                    outer = false;
                } else if (j < b) {
                    let fa = ts_frac(r, side, i + 1u);
                    let fb = ts_frac(r + 1u, side, j + 1u);
                    outer = fa.x * fb.y <= fb.x * fa.y;
                }
                if (outer) {
                    ts_triangle(ts_point(r + 1u, side, j), ts_point(r, side, i), ts_point(r, side, i + 1u));
                    i = i + 1u;
                } else {
                    ts_triangle(ts_point(r + 1u, side, j), ts_point(r, side, i), ts_point(r + 1u, side, j + 1u));
                    j = j + 1u;
                }
            }
        }
    }
    if (ts_n[3] % 2u == 1u) {
        ts_triangle(ts_point(rings, 2u, 0u), ts_point(rings, 0u, 0u), ts_point(rings, 1u, 0u));
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// Integer partitioning: equal segments, rounded up; uniform factors give n^2-like counts (n = 5: 37 = 24 + 12 + the
    /// centre triangle).
    #[test]
    fn integer_pattern() {
        assert_eq!(factor(4.2, PART_INTEGER, 64.0), (5.0, 5));
        assert_eq!(partition(4.0, 4, PART_INTEGER), vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        for (n, t) in [(1, 1), (2, 6), (3, 13), (4, 24), (5, 37)] {
            let p = TriPattern::new([n as f32; 3], n as f32, PART_INTEGER, 64.0).unwrap();
            assert_eq!(p.count(), t, "n {n}");
            assert_eq!(p.triangles().len(), t, "n {n}");
        }
        assert!(TriPattern::new([1.0, 0.0, 1.0], 1.0, PART_INTEGER, 64.0).is_none());
        assert!(TriPattern::new([1.0, f32::NAN, 1.0], 1.0, PART_INTEGER, 64.0).is_none());
    }

    /// Fractional partitions: the next odd / even segment count, mirrored, uniform at odd / even factors, the short
    /// segment at the corner for odd 1 < f < 3 and at the centre for even 2 < f < 4.
    #[test]
    fn fractional_partitions() {
        assert_eq!(factor(3.0, PART_ODD, 64.0).1, 3);
        assert_eq!(factor(3.5, PART_ODD, 64.0).1, 5);
        assert_eq!(factor(0.5, PART_ODD, 64.0).1, 1);
        assert_eq!(factor(2.5, PART_EVEN, 64.0).1, 4);
        assert_eq!(factor(70.0, PART_EVEN, 64.0).1, 64);
        let uni = partition(5.0, 5, PART_ODD);
        for (k, x) in uni.iter().enumerate() {
            assert!((x - k as f32 / 5.0).abs() < 2e-5, "{uni:?}");
        }
        let p = partition(2.0, 3, PART_ODD);
        let s = (1.0 - 1.0 / 2.0) / 2.0;
        assert!((p[1] - s).abs() < 2e-5 && (p[2] - (1.0 - s)).abs() < 2e-5, "{p:?}");
        let e = partition(3.0, 4, PART_EVEN);
        assert!((e[1] - 1.0 / 3.0).abs() < 2e-5 && e[2] == 0.5, "{e:?}");
        for f in [1.3f32, 4.7, 7.9, 12.2, 33.3, 62.9] {
            for mode in [PART_ODD, PART_EVEN] {
                let (fx, n) = factor(f, mode, 64.0);
                let p = partition(fx, n, mode);
                assert_eq!(p.len(), n as usize + 1);
                for k in 0..=n as usize {
                    assert_eq!(p[k], 1.0 - p[n as usize - k], "f {f} mode {mode}: {p:?}");
                    if k > 0 {
                        assert!(p[k] >= p[k - 1], "f {f} mode {mode}: {p:?}");
                    }
                }
            }
        }
    }

    /// Every pattern covers the domain once: the (clockwise-positive) areas sum to the domain's, none is wound
    /// backwards, and the edge points are the patch edges' partitions (watertight).
    #[test]
    fn patterns_tile_the_domain() {
        let area = |t: &[[f32; 3]; 3]| {
            let (a, b, c) = (t[0], t[1], t[2]);
            0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]))
        };
        for mode in [PART_INTEGER, PART_ODD, PART_EVEN] {
            for e in [[1.0, 1.0, 1.0], [5.0, 5.0, 5.0], [2.0, 7.3, 3.1], [12.5, 1.0, 9.9], [63.0, 64.0, 2.2]] {
                for inside in [1.0f32, 2.6, 5.0, 8.5, 40.0] {
                    let p = TriPattern::new(e, inside, mode, 64.0).unwrap();
                    let tris = p.triangles();
                    assert_eq!(tris.len(), p.count());
                    let total: f32 = tris.iter().map(area).sum();
                    assert!((total - 0.5).abs() < 1e-3, "mode {mode} e {e:?} inside {inside}: area {total}");
                    for t in &tris {
                        assert!(area(t) >= -1e-6, "mode {mode} e {e:?} inside {inside}: {t:?}");
                    }
                    // the points on the U == 0 edge are exactly that edge's partition (v = 1 - x along corners 1 -> 2)
                    let mut on: Vec<f32> = tris.iter().flat_map(|t| t.iter()).filter(|q| q[0] == 0.0).map(|q| q[2]).collect();
                    on.sort_by(f32::total_cmp);
                    on.dedup();
                    assert_eq!(on, p.edges[0], "mode {mode} e {e:?} inside {inside}");
                }
            }
        }
    }
}
