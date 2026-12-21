// The note decal glows: Custom/CustomParticles on Unity's Quad.
//   ARROW_GLOW  NoteArrowGlow.mat (_FOGTYPE_ALPHA): Blend One One, alpha Zero One
//   CIRCLE_GLOW NoteCircleGlow.mat (_FOGTYPE_LERP _WHITEBOOSTTYPE_ALWAYS): Blend One OneMinusSrcAlpha, alpha Zero One
// The alpha pair Zero One keeps the bloom mask. The chain link's Circle uses the circle glow material.
// Instance = the note's: p[0] = _Color (linear rgb), p[3].x = _Color.a (_defaultColorAlpha 1 × the
// DisappearingArrowController transparency), p[3].y = flags, p[4].y = the viewer's dot paint slot (in place of the note
// color and without the white boost, which would keep the dot's middle white).
const FOG_START = 49.0;
const FOG_SCALE = 1.0;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) inst: u32,
    @location(2) sq_dist: f32,
    @location(3) editor_fade: f32,
    @location(4) local_xy: vec2<f32>,
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    let flags = flags_of(inst.p[3].y);
    if (flags & FLAG_DECALS) == 0u {
        o.clip = HIDDEN;
        return o;
    }
#ifdef ARROW_GLOW
    let local = v.position * vec3(0.56, 0.28, 0.5504084) + vec3(0.0, 0.1036, -0.25320023);
#else
    var local = v.position * 0.5 + vec3(0.0, 0.0, -0.25320023);
    if (flags & FLAG_LINK) != 0u {
        local = v.position * 0.1 + vec3(0.0, 0.0, -0.2478);
    }
#endif
    o.uv = v.uv;
    o.local_xy = v.position.xy;
    let wp = inst.model * vec4(local, 1.0);
    let dc = wp.xyz - frame.camera_pos.xyz;
    o.sq_dist = dot(dc, dc);
    o.editor_fade = 1.0;
    if editor_fade_on() {
        o.editor_fade = editor_fade(wp.xyz);
    }
    o.clip = frame.view_proj * wp;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let inst = instances[i.inst];
    let g = globals();
#ifdef ARROW_GLOW
    let t = textureSample(arrow_glow_tex, arrow_glow_samp, i.uv).a;
#else
    let t = textureSample(circle_glow_tex, circle_glow_samp, i.uv).a;
    let tick_d = abs(i.local_xy - vec2(0.0, 0.345)) - vec2(0.018, 0.055);
    let tick_dist = max(tick_d.x, tick_d.y);
    let tick_aa = max(fwidth(tick_dist), 0.004);
#endif
    let a = inst.p[3].x * t;
    var a_out = clamp(a, 0.0, 1.0) * a;
    var clarity = 1.0;
    if editor_fade_on() {
        clarity = i.editor_fade;
#ifdef CIRCLE_GLOW
        a_out *= clarity;
#endif
    } else if frame.fog_tex.z > 0.5 {
        clarity = 1.0 / (1.0 + max(0.0, max(0.0, (i.sq_dist - FOG_START) * FOG_SCALE - frame.fog.y) * frame.fog.x));
    }
#ifdef ARROW_GLOW
    a_out *= clarity;
#endif
    var c = inst.p[0].rgb * a_out;
#ifdef CIRCLE_GLOW
    let haze = select(vec3(0.0), object_fog_color(i.clip.xy), frame.fog_tex.z > 0.5);
    let slot = hl_slot(inst.p[4].y);
    if slot != 0u {
        let dot_color = paint_at(slot, i.uv.x + hl_phase());
        return vec4(mix(dot_color * a_out, haze * a_out, 1.0 - clarity), a_out);
    }
    c = mix(c, haze * a_out, 1.0 - clarity);
    // the white boost is linear in the clarity, after the lerp
    c = clamp(c + vec3(clarity * a_out * g.base_color_boost - g.base_color_boost_threshold), vec3(0.0), vec3(1.0));
    if instances[0].p[2].w > 0.5 && (flags_of(inst.p[3].y) & FLAG_LINK) == 0u {
        let tick_a = clamp(0.5 - tick_dist / tick_aa, 0.0, 1.0) * inst.p[3].x * clarity;
        if tick_a > 0.0 {
            c = vec3(1.0) * tick_a + c * (1.0 - tick_a);
            a_out = tick_a + a_out * (1.0 - tick_a);
        }
    }
#endif
    return vec4(c, a_out);
}
