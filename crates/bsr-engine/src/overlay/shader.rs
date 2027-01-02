pub(crate) const SHADER: &str = r#"
struct Globals { view_proj: mat4x4<f32>, eye: vec4<f32>, viewport: vec4<f32>, ortho: vec4<f32> };
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3(0.055)) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

struct LineOut { @builtin(position) pos: vec4<f32>, @location(0) color: vec4<f32> };

@vertex fn vs_line(@location(0) p: vec3<f32>, @location(1) c: vec4<f32>) -> LineOut {
    var o: LineOut;
    o.pos = g.view_proj * vec4(p, 1.0);
    o.color = c;
    return o;
}

@fragment fn fs_line(i: LineOut) -> @location(0) vec4<f32> {
    return vec4(to_linear(i.color.rgb), i.color.a);
}

struct TriOut { @builtin(position) pos: vec4<f32>, @location(0) color: vec4<f32>, @location(1) normal: vec3<f32> };

@vertex fn vs_tri(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) c: vec4<f32>) -> TriOut {
    var o: TriOut;
    o.pos = g.view_proj * vec4(p, 1.0);
    o.color = c;
    o.normal = n;
    return o;
}

// a fixed key light from above and behind the default camera, plus ambient (a three.js MeshStandardMaterial stand-in)
@fragment fn fs_tri(i: TriOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    let l = normalize(vec3(0.3, 0.8, -0.5));
    let k = 0.45 + 0.55 * max(dot(n, l), 0.0);
    return vec4(to_linear(i.color.rgb) * k, i.color.a);
}

struct QuadOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) @interpolate(flat) kind: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) color2: vec4<f32>,
    @location(5) params: vec4<f32>,
    // the quad's atlas rectangle (u0, v0, u1, v1)
    @location(6) @interpolate(flat) rect: vec4<f32>,
};

@vertex fn vs_quad(@builtin(vertex_index) vi: u32, @location(0) origin: vec4<f32>, @location(1) u: vec4<f32>, @location(2) v: vec4<f32>,
                   @location(3) uv: vec4<f32>, @location(4) color: vec4<f32>, @location(5) color2: vec4<f32>, @location(6) params: vec4<f32>) -> QuadOut {
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corners[vi];
    var o: QuadOut;
    let p = origin.xyz + u.xyz * c.x + v.xyz * c.y;
    o.pos = g.view_proj * vec4(p, 1.0);
    o.uv = mix(uv.xy, uv.zw, c);
    o.local = c;
    o.kind = vec2(origin.w, u.w);
    o.color = color;
    o.color2 = color2;
    o.params = params;
    o.rect = uv;
    return o;
}

fn median3(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

@fragment fn fs_quad(i: QuadOut) -> @location(0) vec4<f32> {
    // derivatives and the atlas sample first (uniform control flow), the kind's shape after.
    // The sample stays half a texel inside the quad's rectangle: the atlas holds its parts edge to edge (text-atlas.js:
    // the MSDF font, the sprites, the TMP font), so a bilinear sample at a rectangle's edge blended in the neighbouring
    // part's texel, which each part's own texture (clamp to edge) never did: the MSDF '2' at the font's right edge read
    // the sprites' empty texels, "inside" for the negated MSDF (a bar after every '2': the FPS counter's), the
    // MissedNote sprite's left edge the font's white, TMP's bold ellipsis's top edge the empty texels again.
    let lo = min(i.rect.xy, i.rect.zw);
    let hi = max(i.rect.xy, i.rect.zw);
    let inset = min(vec2(0.5) / g.viewport.zw, (hi - lo) * 0.5);
    let texel = textureSample(atlas, samp, clamp(i.uv, lo + inset, hi - inset));
    let s = texel.rgb;
    // A-Frame's msdf shader with the text default negate: the signed distance 0.5 - median(r, g, b), alpha over a
    // screen pixel
    let sd = 0.5 - median3(s.r, s.g, s.b);
    let w = max(fwidth(sd), 1e-5);
    let glyph = clamp(sd / w + 0.5, 0.0, 1.0);
    // TextMesh Pro's SDF scale: atlas texels per screen pixel (the atlas size in viewport.zw), its length over x and y
    let texels = length(fwidth(i.uv * g.viewport.zw));
    let px = fwidth(i.local);
    let kind = i32(i.kind.x + 0.5);
    let opacity = i.kind.y;
    var col = to_linear(i.color.rgb);
    var a = i.color.a;
    if (kind == 0) {
        if (i.params.y > 0.5) {
            // TMP_SDF's vertex scale: rsqrt(dot(pixelSize, pixelSize)) · xScale · _GradientScale, pixelSize = w /
            // (P · _ScreenParams) per axis: that is 2 x the screen pixels per unit (NDC spans 2 per screen), so
            // scale = √2 · _GradientScale · pixels per texel = 2 · _GradientScale / texels (texels: √2 x texels per pixel
            // here). Without the factor 2 the edge is twice as soft and the gaps between the strokes fill.
            let scale = 2.0 * i.params.z / max(texels, 1e-6);
            let soft = scale / (1.0 + i.params.w * scale);
            a = a * clamp((sd + i.params.x) * soft + 0.5, 0.0, 1.0);
        } else {
            a = a * glyph;
        }
    } else if (kind == 4) {
        col = col * to_linear(texel.rgb);
        a = a * texel.a;
    } else if (kind == 2) {
        // multiplier-ring.js `ring` shader: radiusInner / radiusOuter on the squared uv radius; the filled part from 9
        // o'clock clockwise by the progress (the plane's v runs down)
        let p = i.local * 2.0 - vec2(1.0);
        let r2 = dot(p, p);
        let edge = max(px.x, px.y) * 2.0;
        let inside = clamp((1.0 - r2) / (2.0 * edge) + 0.5, 0.0, 1.0) * clamp((r2 - i.params.x) / (2.0 * edge) + 0.5, 0.0, 1.0);
        let ang = atan2(p.y, p.x);
        let from9 = fract((ang - 3.14159265) / 6.28318531 + 1.0);
        let filled = select(0.0, 1.0, from9 <= i.params.y || i.params.y >= 1.0);
        a = a * inside * filled;
    } else if (kind == 3) {
        // gameMenu.html's slice9 panel stand-in: a rounded rectangle, its border in color2
        let size = i.params.xy;
        let q = abs((i.local - vec2(0.5)) * size) - (size * 0.5 - vec2(i.params.w));
        let d = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - i.params.w;
        let unit = max(px.x * size.x, px.y * size.y);
        let shape = clamp(-d / unit + 0.5, 0.0, 1.0);
        let border = clamp((d + i.params.z) / unit + 0.5, 0.0, 1.0);
        col = mix(col, to_linear(i.color2.rgb), border);
        a = mix(i.color.a, i.color2.a, border) * shape;
    }
    return vec4(col, a * opacity);
}

struct TrailU { blade: array<vec4<f32>, 2>, good: vec4<f32>, bad: vec4<f32>, params: vec4<f32>, lengths: vec4<f32> };
@group(1) @binding(0) var<uniform> tu: TrailU;

struct TrailOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) td: f32, @location(2) @interpolate(flat) hand: u32, @location(3) @interpolate(flat) tip: u32 };

// from `p` toward the camera: its position minus p, or an orthographic side view's backward axis (parallel rays)
fn to_cam(p: vec3<f32>) -> vec3<f32> {
    if g.ortho.w > 0.5 {
        return g.ortho.xyz;
    }
    return g.eye.xyz - p;
}

// a camera-facing ribbon of `thickness` along the blade's tip path (trail.js slim: velocity (0, 1, 0))
fn tip_ribbon(p: vec3<f32>, forward: vec3<f32>, u: f32, thickness: f32) -> vec3<f32> {
    let look_from = p + forward;
    let x_offset = (u - 0.5) * thickness;
    let look_up = to_cam(look_from);
    let look_x_axis = normalize(cross(look_up, vec3(0.0, 1.0, 0.0)));
    return look_from + look_x_axis * x_offset;
}

// trail.js TRAILS vertex shaders (three.js space there; the same vectors here in Unity space). Instances 0 / 1: the
// style's strips (left / right saber), 2 / 3: the viewer's tip trail over the same strips.
@vertex fn vs_trail(@builtin(instance_index) instance: u32, @location(0) p: vec3<f32>, @location(1) data: vec4<f32>, @location(2) uv: vec2<f32>) -> TrailOut {
    var o: TrailOut;
    let hand = instance % 2u;
    let kind = i32(select(tu.params.x, tu.params.y, hand == 1u) + 0.5);
    let blade_len = select(tu.lengths.x, tu.lengths.y, hand == 1u);
    let cover = tu.params.z;
    let forward = normalize(data.xyz);
    var pos = p;
    if (instance >= 2u) {
        // the tip trail: a thin ribbon (2.5 cm) along the tip's path
        pos = tip_ribbon(p, forward * blade_len, uv.x, 0.025);
    } else if (kind == 3) {
        // slim: thickness 0.06 (the viewer's width scales it)
        pos = tip_ribbon(p, forward * blade_len, uv.x, 0.06 * cover);
    } else {
        var fo = 0.1 + 0.9 * uv.x;
        if (kind == 1) { fo = 0.6 + 0.4 * uv.x; }
        // the viewer's width: the style's span toward the tip by `cover`
        if (cover != 1.0) { fo = 1.0 - cover * (1.0 - fo); }
        pos = p + forward * (fo * blade_len);
    }
    o.pos = g.view_proj * vec4(pos, 1.0);
    o.uv = uv;
    o.td = data.w;
    o.hand = hand;
    o.tip = select(0u, 1u, instance >= 2u);
    return o;
}

fn lerp4(a: vec4<f32>, b: vec4<f32>, t: f32) -> vec4<f32> { return a + (b - a) * t; }

fn slim_fade(x: f32, y: f32) -> f32 {
    let pi = 3.1415926;
    let r0 = y / 0.1;
    let r1 = (y - 0.1) / 0.4;
    let r2 = (y - 0.5) / 0.5;
    let s0 = select(0.0, 1.0, r0 >= 0.0 && r0 <= 1.0) * pow(max(r0, 0.0), 0.6);
    let m = mix(1.0, 0.4, (cos(pi * (1.0 - r1)) + 1.0) / 2.0);
    let s1 = select(0.0, 1.0, r1 > 0.0 && r1 <= 1.0) * m;
    let e = mix(0.4, 0.0, (cos(pi * (1.0 - r2)) + 1.0) / 2.0);
    let s2 = select(0.0, 1.0, r2 > 0.0 && r2 <= 1.0) * e;
    return clamp((s0 + s1 + s2 - x) / 0.3, 0.0, 1.0);
}

// trail.js TRAILS fragment shaders (additive: the result is added to the frame)
@fragment fn fs_trail(i: TrailOut) -> @location(0) vec4<f32> {
    let kind = i32(select(tu.params.x, tu.params.y, i.hand == 1u) + 0.5);
    let blade = select(tu.blade[0], tu.blade[1], i.hand == 1u);
    let tip = vec4(1.0);
    var col = vec4(0.0);
    if (i.tip == 1u) {
        // the viewer's tip trail: a white-hot core in the blade's color, fading toward the tail (uv.y 1 at the head)
        let x = abs(i.uv.x - 0.5) * 2.0;
        let across = clamp(1.0 - x * x, 0.0, 1.0);
        let along = pow(clamp(i.uv.y, 0.0, 1.0), 1.5);
        col = lerp4(blade, tip, 0.55 * (1.0 - x)) * (across * along);
    } else if (kind == 0) {
        let edge = clamp((1.0 - i.uv.x) / 0.014, 0.0, 1.0);
        let null_fade = pow(i.uv.y, 2.0) * pow(i.uv.x, 0.4);
        let tip_fade = 0.8 * pow(i.uv.x, 10.0 + 60.0 * (1.0 - i.uv.y)) * pow(i.uv.y, 0.4);
        col = lerp4(blade * null_fade, tip, tip_fade) * edge;
    } else if (kind == 1) {
        let edge = clamp((1.0 - i.uv.x) / 0.022, 0.0, 1.0);
        let null_fade = pow(i.uv.y, 0.8) * pow(i.uv.x, 0.6);
        let tip_fade = 0.2 * pow(i.uv.x, 10.0 + 60.0 * (1.0 - i.uv.y)) * pow(i.uv.y, 0.4);
        col = lerp4(blade * null_fade, tip, tip_fade) * edge;
    } else if (kind == 2) {
        let edge = clamp((1.0 - i.uv.x) / 0.022, 0.0, 1.0);
        let null_fade = i.uv.y * pow(i.uv.x, 0.2);
        let neutral = clamp(i.td / 0.15, 0.0, 1.0);
        let bad = clamp((i.td - 0.15) / 0.15, 0.0, 1.0);
        var c = lerp4(tu.good, vec4(1.0, 1.0, 0.0, 1.0), neutral);
        c = lerp4(c, tu.bad, bad);
        col = c * null_fade * edge;
    } else {
        let x = abs(i.uv.x - 0.5) * 2.0;
        let y = 1.0 - i.uv.y;
        col = lerp4(blade, tip, 0.4) * slim_fade(x, y);
    }
    // three.js AdditiveBlending (SrcAlpha, One) of a gl_FragColor in the JS player's (gamma) output: linearized here
    let a = clamp(col.a, 0.0, 1.0);
    return vec4(to_linear(max(col.rgb, vec3(0.0))), a);
}

struct StrokeOut {
    @builtin(position) pos: vec4<f32>,
    // pixels from the first end: along the stroke, across it
    @location(0) at: vec2<f32>,
    // its length, the half widths at both ends, the outline (pixels)
    @location(1) @interpolate(flat) shape: vec4<f32>,
    @location(2) @interpolate(flat) from_color: vec4<f32>,
    @location(3) @interpolate(flat) to_color: vec4<f32>,
    @location(4) @interpolate(flat) behind: f32,
};

@vertex fn vs_stroke(
    @builtin(vertex_index) vi: u32,
    @location(0) from_width: vec4<f32>,
    @location(1) to_radius: vec4<f32>,
    @location(2) from_color: vec4<f32>,
    @location(3) to_color: vec4<f32>,
    @location(4) style: vec4<f32>,
) -> StrokeOut {
    var o: StrokeOut;
    o.from_color = from_color;
    o.to_color = to_color;
    o.behind = style.x;
    var a = g.view_proj * vec4(from_width.xyz, 1.0);
    var b = g.view_proj * vec4(to_radius.xyz, 1.0);
    // reversed Z: w - z is 0 on the near plane
    let da = a.w - a.z;
    let db = b.w - b.z;
    if (da <= 0.0 && db <= 0.0) {
        o.pos = vec4(0.0, 0.0, -1.0, 1.0);
        return o;
    }
    let full_a = a;
    if (da < 0.0) { a = mix(a, b, da / (da - db)); }
    if (db < 0.0) { b = mix(full_a, b, da / (da - db)); }
    let half_view = g.viewport.xy * 0.5;
    let pa = a.xy / a.w * half_view;
    let pb = b.xy / b.w * half_view;
    let scale = max(g.viewport.y / 1080.0, 1.0);
    let row = vec3(g.view_proj[0].y, g.view_proj[1].y, g.view_proj[2].y);
    let metre = length(row) * half_view.y;
    let ra = max(from_width.w * 0.5 * scale, to_radius.w * metre / a.w);
    let rb = max(from_width.w * 0.5 * scale, to_radius.w * metre / b.w);
    let len = length(pb - pa);
    let along = select(vec2(1.0, 0.0), (pb - pa) / max(len, 1e-6), len > 1e-3);
    let across = vec2(-along.y, along.x);
    let edge = max(ra, rb) + 1.0;
    let end = vi == 1u || vi == 2u || vi == 4u;
    let side = select(-1.0, 1.0, vi == 2u || vi == 4u || vi == 5u);
    o.at = vec2(select(-edge, len + edge, end), side * edge);
    let p = pa + along * o.at.x + across * o.at.y;
    o.pos = vec4(p / half_view, select(a.z / a.w, b.z / b.w, end), 1.0);
    o.shape = vec4(len, ra, rb, style.y * scale);
    return o;
}

fn stroke_color(i: StrokeOut) -> vec4<f32> {
    let along = clamp(i.at.x, 0.0, i.shape.x);
    let t = along / max(i.shape.x, 1e-6);
    let inside = mix(i.shape.y, i.shape.z, t) - distance(i.at, vec2(along, 0.0));
    let color = mix(i.from_color, i.to_color, t);
    let alpha = color.a * clamp(inside + 0.5, 0.0, 1.0);
    let outline = 1.0 - clamp(inside - i.shape.w + 0.5, 0.0, 1.0);
    let shade = select(1.0, 1.0 - 0.85 * outline, i.shape.w > 0.0);
    return vec4(to_linear(color.rgb) * shade, alpha);
}

@fragment fn fs_stroke(i: StrokeOut) -> @location(0) vec4<f32> {
    let c = stroke_color(i);
    if (c.a < 0.02) { discard; }
    return c;
}

@fragment fn fs_stroke_behind(i: StrokeOut) -> @location(0) vec4<f32> {
    let c = stroke_color(i);
    if (c.a * i.behind < 0.01) { discard; }
    return vec4(c.rgb, c.a * i.behind);
}
"#;
