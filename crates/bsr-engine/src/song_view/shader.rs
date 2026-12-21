pub(crate) const SHADER: &str = r#"
struct U {
    view_proj: mat4x4<f32>,
    // width, height, 1 / width, 1 / height
    viewport: vec4<f32>,
    // first and last time, their z
    window: vec4<f32>,
    // the grid's span across (x0, x1), the lanes' half width, a grid line's alpha beside the lanes
    grid: vec4<f32>,
    // fade metres at the near and the far end
    fade: vec4<f32>,
    // the spectrogram's low and high edge across, its height, stored frames per second
    spec: vec4<f32>,
    // cos and sin of the flat image's tilt, its height over the floor, a stored frame's middle past its index
    spec_shape: vec4<f32>,
    // bins, level 0's frames, frames per texture row, the height field's first frame
    spec_layout: vec4<u32>,
    // levels 1 and 2: offset, count
    spec_levels: vec4<u32>,
    // frames per height field row, its rows, knots, its columns
    counts: vec4<u32>,
    // time, z, yaw (degrees) of the times after it, -
    knots: array<vec4<f32>, 32>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var spectrogram: texture_2d<f32>;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3(0.055)) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

// bsr_game::song_view::SongLayout::segment: the knot whose span (its time, the next one's] holds t
fn segment(t: f32) -> u32 {
    let n = u.counts.z;
    var lo = 0u;
    var hi = n;
    // the first knot with time >= t
    loop {
        if (lo >= hi) { break; }
        let mid = (lo + hi) / 2u;
        if (u.knots[mid].x < t) { lo = mid + 1u; } else { hi = mid; }
    }
    return min(max(lo, 1u) - 1u, n - 2u);
}

fn z_in(k: u32, t: f32) -> f32 {
    let a = u.knots[k];
    let b = u.knots[k + 1u];
    var f = 0.0;
    if (b.x > a.x) { f = (t - a.x) / (b.x - a.x); }
    return a.y + (b.y - a.y) * f;
}

// a lane direction (x across, z along) in the world, turned by knot k's yaw (glam's Quat::from_rotation_y)
fn turn(k: u32, x: f32, z: f32) -> vec2<f32> {
    let r = radians(u.knots[k].z);
    let c = cos(r);
    let s = sin(r);
    return vec2(x * c + z * s, z * c - x * s);
}

// the lane point (x across, y up) at song time t in knot k's span
fn lane_point_in(k: u32, x: f32, y: f32, t: f32) -> vec3<f32> {
    let p = turn(k, x, z_in(k, t));
    return vec3(p.x, y, p.y);
}

fn lane_point(x: f32, y: f32, t: f32) -> vec3<f32> {
    return lane_point_in(segment(t), x, y, t);
}

fn lane_z(t: f32) -> f32 {
    return z_in(segment(t), t);
}

fn fade_at(z: f32) -> f32 {
    let near = clamp((z - u.window.z) / max(u.fade.x, 1e-4), 0.0, 1.0);
    let far = clamp((u.window.w - z) / max(u.fade.y, 1e-4), 0.0, 1.0);
    return near * far;
}

fn screen(c: vec4<f32>) -> vec2<f32> {
    return c.xy / c.w * u.viewport.xy * 0.5;
}

struct LineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) across: f32,
    // fading out where the next line of its kind comes close
    @location(2) lod: f32,
    @location(3) lane_x: f32,
    @location(4) @interpolate(flat) flags: u32,
    // the lane z: a rail fades along its length
    @location(5) z: f32,
};

const EPS: f32 = 1e-3;

@vertex fn vs_line(@builtin(vertex_index) vi: u32, @location(0) t: vec2<f32>, @location(1) xs: vec2<f32>,
                   @location(2) color: vec4<f32>, @location(3) width: f32, @location(4) line_y: f32,
                   @location(5) line_flags: f32, @location(6) spacing: f32) -> LineOut {
    var o: LineOut;
    let flags = u32(line_flags + 0.5);
    var x = xs;
    if ((flags & 1u) != 0u) { x = u.grid.xy; }
    let lo = u.window.x;
    let hi = u.window.y;
    let inside = max(t.x, t.y) >= lo && min(t.x, t.y) <= hi;
    if (!inside) {
        o.pos = vec4(0.0, 0.0, -2.0, 1.0);
        return o;
    }
    let t0 = clamp(t.x, lo, hi);
    let t1 = clamp(t.y, lo, hi);
    let y = line_y + u.fade.z;
    let w0 = lane_point(x.x, y, t0);
    let w1 = lane_point(x.y, y, t1);
    var corners = array<vec2<f32>, 6>(vec2(0.0, -1.0), vec2(1.0, -1.0), vec2(0.0, 1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let corner = corners[vi];
    var world = w0;
    var tc = t0;
    o.lane_x = x.x;
    if (corner.x > 0.5) { world = w1; tc = t1; o.lane_x = x.y; }
    let k = segment(tc);
    let along = vec2(x.y - x.x, z_in(k, t1) - z_in(k, t0));
    var side = vec2(0.0, 1.0);
    if (length(along) > 1e-6) { let n = normalize(along); side = vec2(-n.y, n.x); }
    let sw = turn(k, side.x, side.y);
    let off = vec3(sw.x, 0.0, sw.y) * (width * 0.5);
    o.lod = 1.0;
    if (spacing > 0.0) {
        let cn = u.view_proj * vec4(lane_point(o.lane_x, y, tc + spacing), 1.0);
        let cw = u.view_proj * vec4(world, 1.0);
        if (cn.w > EPS && cw.w > EPS) {
            let gap = length(screen(cn) - screen(cw));
            o.lod = smoothstep(2.0, 6.0, gap);
        }
    }
    o.pos = u.view_proj * vec4(world + off * corner.y, 1.0);
    o.across = corner.y;
    o.color = color;
    o.z = z_in(k, tc);
    o.flags = flags;
    return o;
}

@fragment fn fs_line(i: LineOut) -> @location(0) vec4<f32> {
    let edge = 1.0 - abs(i.across);
    let aa = max(fwidth(i.across), 1e-4);
    let cover = clamp(edge / aa, 0.0, 1.0);
    var a = i.color.a * fade_at(i.z) * cover * i.lod;
    if ((i.flags & 1u) != 0u && abs(i.lane_x) > u.grid.z + 1e-3) { a = a * u.grid.w; }
    return vec4(to_linear(i.color.rgb), a);
}

// the editor timeline's magma
fn magma(v: f32) -> vec3<f32> {
    var stops = array<vec3<f32>, 9>(
        vec3(0.0, 0.0, 4.0), vec3(28.0, 16.0, 68.0), vec3(79.0, 18.0, 123.0), vec3(129.0, 37.0, 129.0),
        vec3(181.0, 54.0, 122.0), vec3(229.0, 80.0, 100.0), vec3(251.0, 135.0, 97.0), vec3(254.0, 194.0, 135.0),
        vec3(252.0, 253.0, 191.0));
    let x = clamp(v, 0.0, 1.0) * 8.0;
    let i = min(u32(x), 7u);
    return mix(stops[i], stops[i + 1u], x - f32(i)) / 255.0;
}

// stored frame `index` (any level's) of bin `bin`
fn texel(index: u32, bin: u32) -> f32 {
    let per_row = u.spec_layout.z;
    let p = vec2(bin + (index % per_row) * u.spec_layout.x, index / per_row);
    return textureLoad(spectrogram, vec2<i32>(p), 0).r;
}

// bilinear between the level's frames (centres on integer x) and the bins (centres on integer y); none outside
fn bilinear(offset: u32, count: u32, x: f32, y: f32) -> f32 {
    let bins = u.spec_layout.x;
    let yc = clamp(y, 0.0, f32(bins) - 1.0);
    let b0 = u32(yc);
    let b1 = min(b0 + 1u, bins - 1u);
    let fy = yc - f32(b0);
    let x0 = floor(x);
    var v = vec2(0.0);
    for (var j = 0; j < 2; j = j + 1) {
        let f = i32(x0) + j;
        if (f >= 0 && f < i32(count)) {
            let at = offset + u32(f);
            v[j] = mix(texel(at, b0), texel(at, b1), fy);
        }
    }
    return mix(v.x, v.y, x - x0);
}

// The spectrogram at song time t, `across` 0..1 low to high, averaged over the pixel's footprint: a far stretch reads
// the coarser levels (means of 8 and 64 frames).
fn spec_sample(t: f32, across: f32) -> f32 {
    let x = t * u.spec.w - u.spec_shape.w;
    let y = across * f32(u.spec_layout.x) - 0.5;
    let fx = fwidth(x);
    let fy = fwidth(y);
    var offset = 0u;
    var count = u.spec_layout.y;
    var lx = x;
    var scale = 1.0;
    if (fx > 24.0) {
        offset = u.spec_levels.z;
        count = u.spec_levels.w;
        lx = (x - 31.5) / 64.0;
        scale = 64.0;
    } else if (fx > 3.0) {
        offset = u.spec_levels.x;
        count = u.spec_levels.y;
        lx = (x - 3.5) / 8.0;
        scale = 8.0;
    }
    let lw = fx / scale;
    let nt = u32(clamp(ceil(lw), 1.0, 4.0));
    var nb = 1u;
    if (fy > 1.5) { nb = 2u; }
    var sum = 0.0;
    for (var i = 0u; i < nt; i = i + 1u) {
        let tx = lx + lw * ((f32(i) + 0.5) / f32(nt) - 0.5);
        for (var j = 0u; j < nb; j = j + 1u) {
            let ty = y + fy * ((f32(j) + 0.5) / f32(nb) - 0.5);
            sum = sum + bilinear(offset, count, tx, ty);
        }
    }
    return sum / f32(nt * nb);
}

// the strip's point `across` (0 its low edge, 1 its high edge by the lanes) at height h over its plane: the flat image
// turns up about its high edge by the tilt
fn strip_point(k: u32, across: f32, h: f32, t: f32) -> vec3<f32> {
    let span = u.spec.y - u.spec.x;
    let d = (1.0 - across) * abs(span);
    let c = u.spec_shape.x;
    let s = u.spec_shape.y;
    let x = u.spec.y - sign(span) * (d * c - h * s);
    return lane_point_in(k, x, u.spec_shape.z + u.fade.z + d * s + h * c, t);
}

struct SpecOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) t: f32,
    @location(1) across: f32,
    @location(2) z: f32,
};

// One quad per knot span of the window: the image is flat within a span.
@vertex fn vs_flat(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> SpecOut {
    var o: SpecOut;
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corners[vi];
    let t = mix(u.knots[ii].x, u.knots[ii + 1u].x, c.y);
    o.pos = u.view_proj * vec4(strip_point(ii, c.x, 0.0, t), 1.0);
    o.t = t;
    o.across = c.x;
    o.z = z_in(ii, t);
    return o;
}

fn song_frames(t: f32) -> bool {
    let x = t * u.spec.w - u.spec_shape.w;
    return x >= -0.5 && x <= f32(u.spec_layout.y) - 0.5;
}

@fragment fn fs_flat(i: SpecOut) -> @location(0) vec4<f32> {
    let v = spec_sample(i.t, i.across);
    var a = fade_at(i.z);
    if (!song_frames(i.t)) { a = 0.0; }
    return vec4(to_linear(magma(v)), a);
}

// Peak amplitude of the 1-bin waveform store at song time t, taking the max over the pixel's time footprint.
fn wave_sample(t: f32) -> f32 {
    let x = t * u.spec.w - u.spec_shape.w;
    let fx = fwidth(x);
    var offset = 0u;
    var count = u.spec_layout.y;
    var lx = x;
    var scale = 1.0;
    if (fx > 24.0) {
        offset = u.spec_levels.z;
        count = u.spec_levels.w;
        lx = (x - 31.5) / 64.0;
        scale = 64.0;
    } else if (fx > 3.0) {
        offset = u.spec_levels.x;
        count = u.spec_levels.y;
        lx = (x - 3.5) / 8.0;
        scale = 8.0;
    }
    let lw = fx / scale;
    let nt = u32(clamp(ceil(lw), 1.0, 4.0));
    var peak = 0.0;
    for (var i = 0u; i < nt; i = i + 1u) {
        let tx = lx + lw * ((f32(i) + 0.5) / f32(nt) - 0.5);
        peak = max(peak, bilinear(offset, count, tx, 0.0));
    }
    return peak;
}

@fragment fn fs_waveform(i: SpecOut) -> @location(0) vec4<f32> {
    let amp = wave_sample(i.t);
    let dist = abs(i.across - 0.5) * 2.0;
    let aa = max(fwidth(dist), 0.004);
    let fill = clamp((amp - dist) / aa + 0.5, 0.0, 1.0);
    let axis = clamp((0.012 - dist) / aa + 0.5, 0.0, 1.0) * 0.25;
    let bg_rgb = vec3(0.03, 0.02, 0.06);
    let accent = vec3(142.0, 84.0, 233.0) / 255.0;
    let core = vec3(198.0, 166.0, 255.0) / 255.0;
    let wave_rgb = mix(accent, core, 0.3 * (1.0 - clamp(dist / max(amp, 1e-4), 0.0, 1.0)));
    let rgb = mix(bg_rgb, wave_rgb, max(fill, axis));
    var a = mix(0.55, 0.96, max(fill, axis)) * fade_at(i.z);
    if (!song_frames(i.t)) { a = 0.0; }
    return vec4(to_linear(rgb), a);
}

// One instance per height field row, far to near (seen from the player's side it blends back to front): a strip across
// the columns from the row's frame to the next row's. A vertex stands at the peak of its column's bins over the row's
// frames; the colour is the image's own at each pixel.
@vertex fn vs_relief(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> SpecOut {
    var o: SpecOut;
    let bins = u.spec_layout.x;
    let columns = max(u.counts.w, 1u);
    let step = max(u.counts.x, 1u);
    let row = u.counts.y - 1u - ii + (vi % 2u);
    let first = u.spec_layout.w + row * step;
    let col = vi / 2u;
    let b0 = min(col * bins / columns, bins - 1u);
    let b1 = clamp((col + 1u) * bins / columns, b0 + 1u, bins);
    var v = 0.0;
    let taps = min(step, 8u);
    for (var k = 0u; k < taps; k = k + 1u) {
        let f = first + k * step / taps;
        if (f < u.spec_layout.y) {
            for (var b = b0; b < b1; b = b + 1u) {
                v = max(v, texel(f, b));
            }
        }
    }
    let t = clamp((f32(first) + u.spec_shape.w) / u.spec.w, u.window.x, u.window.y);
    let k = segment(t);
    let fade = fade_at(z_in(k, t));
    let across = f32(col) / f32(columns);
    o.pos = u.view_proj * vec4(strip_point(k, across, v * u.spec.z * fade, t), 1.0);
    o.t = t;
    o.across = across;
    o.z = z_in(k, t);
    return o;
}

@fragment fn fs_relief(i: SpecOut) -> @location(0) vec4<f32> {
    let v = spec_sample(i.t, i.across);
    var a = (0.35 + 0.65 * v) * fade_at(i.z);
    if (!song_frames(i.t)) { a = 0.0; }
    return vec4(to_linear(magma(v)), a);
}
"#;
