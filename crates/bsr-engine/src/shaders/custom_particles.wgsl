// Custom/CustomParticles: the game's unlit additive / transparent uber-shader, which the environments use for far more
// than particles (glow sprites, displays, aurora sheets, smoke and fog planes, light sprites, equalizers).
// Premultiplied output: rgb = _Color.rgb·_Intensity·a, alpha = a·_BloomMultiplier (the bloom mask). The BloomFog
// squared distance is computed per vertex and interpolated, as in the game.
// CP_PARTICLE: a ParticleSystemRenderer's geometry, instanced over the live particles (bsr-particles records).

struct Params {
    color: vec4<f32>,        // _Color (linear)
    main_st: vec4<f32>,      // _MainTex_ST
    mask_st: vec4<f32>,      // _MaskTex_ST
    mask2_st: vec4<f32>,     // _Mask2Tex_ST
    pan: vec4<f32>,          // _UvPanning.xy, _MaskPanning.xy
    pan2: vec4<f32>,         // _Mask2Panning.xy, _TimeOffset, _Custom_Time (0 standard, 1 song time, 2 freeze)
    a: vec4<f32>,            // _Intensity, _AlphaMultiplier, SQUARE_ALPHA, has a main texture (0: alpha 0 = runtime texture)
    b: vec4<f32>,            // _EnableTextureColor, _AlphaChannel, _EnableVertexColor, _VertexChannels
    c: vec4<f32>,            // VERTEX_SQUARE_ALPHA, _RedIsVertexAlpha, _Billboard, _BillboardScale
    d: vec4<f32>,            // _FogType, _FogScale, _FogStartOffset, _EnableHeightFog
    e: vec4<f32>,            // _FogHeightScale, _FogHeightOffset, white boost ALWAYS, _QuestWhiteboostMultiplier
    f: vec4<f32>,            // _WhiteboostRemapStart, _BloomMultiplier, NOISE_DITHERING, alpha clip threshold (-1 off)
    mask: vec4<f32>,         // mask on, _MaskRedIsAlpha, _MaskBlend, _MaskStrength
    mask2: vec4<f32>,        // mask2 on, _Mask2RedIsAlpha, _Mask2Blend, _Mask2Strength
    grad: vec4<f32>,         // gradient on, _GradientPosition, _GradientPanningSpeed, _GradientUseAlpha
    view_align: vec4<f32>,   // on, _ViewAlignFactor, _ViewAlignOffset, _SquareAngleForViewAlignDisappear
    spec: vec4<f32>,         // _SpectrogramBaseValue, _SpectrogramRange, 0, 0
    disp_st: vec4<f32>,      // _DisplacementTex_ST
    disp: vec4<f32>,         // _DisplacementPanning.xy, _DisplacementPanningSpeed, _DisplacementStrength
    disp_axes: vec4<f32>,    // _DisplacementAxes.xyz, 0
    flipbook: vec4<f32>,     // _FlipbookColumns, _FlipbookRows, _FlipbookNonloopableFrames, _FlipbookSpeed
    flipbook2: vec4<f32>,    // _StartTime, 0, 0, 0
    dist_st: vec4<f32>,      // _DistortionTex_ST
    dist: vec4<f32>,         // _DistortionPanning.xy, _DistortionStrength, 0
    dist_axes: vec4<f32>,    // _DistortionAxes.xy, 0, 0
    sec_st: vec4<f32>,       // _SecondaryColorTex_ST
    sec_color: vec4<f32>,    // _SecondaryColor (linear)
    sec_pan: vec4<f32>,      // _SecondaryColorPanning.xy, 0, 0
    custom: vec4<f32>,       // CUSTOM_WRAPPING _CustomPadding.xy, MIPMAP_BIAS _MipmapBias, 0
    dissolve: vec4<f32>,     // DISSOLVE: _DissolveAxisVector.xyz, _DissolveOffset
    dissolve2: vec4<f32>,    // _DissolveGradientWidth, _InvertDissolve, space (0 object, 1 world, 2 world centered), 0
    pixelate: vec4<f32>,     // PIXELATE resolution xy (flipbook cells · _PixelateResolution), the material's _MeshPackingId, 0
#ifdef CP_PARTICLE
    psys_a: vec4<f32>,       // render mode (0 billboard, 1 stretched, 2 horizontal, 3 vertical, 4 mesh), alignment (0 view,
                             // 1 world, 2 local, 3 facing, 4 velocity), _MinParticleSize, _MaxParticleSize
    psys_b: vec4<f32>,       // -pivot.x, -pivot.y, lengthScale, velocityScale
    psys_c: vec4<f32>,       // texture sheet tiles x, y, the draw's index in the particle head, 0
    psys_d: vec4<f32>,       // _SoftFactor, the record stride (vec4s), 0, 0
#endif
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var main_tex: texture_2d<f32>;
@group(1) @binding(2) var main_samp: sampler;
@group(1) @binding(3) var mask_tex: texture_2d<f32>;
@group(1) @binding(4) var mask_samp: sampler;
@group(1) @binding(5) var mask2_tex: texture_2d<f32>;
@group(1) @binding(6) var mask2_samp: sampler;
@group(1) @binding(7) var grad_tex: texture_2d<f32>;
@group(1) @binding(8) var grad_samp: sampler;
@group(1) @binding(9) var disp_tex: texture_2d<f32>;
@group(1) @binding(10) var disp_samp: sampler;
@group(1) @binding(11) var dist_tex: texture_2d<f32>;
@group(1) @binding(12) var dist_samp: sampler;
@group(1) @binding(13) var sec_tex: texture_2d<f32>;
@group(1) @binding(14) var sec_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    // TEXCOORD1 / TEXCOORD2: data channels (the COLOR_ARRAY slot, the SPECTROGRAM_COLOR band and threshold)
    @location(4) uv2: vec2<f32>,
    @location(6) uv3: vec2<f32>,
#ifdef CP_DISPLACEMENT
    @location(5) tangent: vec4<f32>,
#endif
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) uv_mask: vec2<f32>,
    @location(3) uv_mask2: vec2<f32>,
    @location(4) color: vec4<f32>,
    // the squared camera distance, per vertex
    @location(5) sq_dist: f32,
    @location(6) grad_v: f32,
    @location(7) @interpolate(flat) draw: u32,
    @location(8) noise: vec3<f32>,
    @location(9) view_vec: vec3<f32>,
    @location(10) view_normal: vec3<f32>,
    @location(11) eye: f32,
    @location(12) array_color: vec4<f32>,
#ifdef CP_FLIPBOOK
    @location(13) flip_w: vec4<f32>,
#endif
    // DISTORTION_SIMPLE's uv (xy), SECONDARY_COLOR's (zw)
    @location(14) uv_ds: vec4<f32>,
#ifdef CP_DISSOLVE
    // linear in the position, so interpolating it equals the game's interpolated position
    @location(15) dissolve: f32,
#endif
};

#ifdef CP_DISSOLVE
fn dissolve_distance(pos: vec3<f32>) -> f32 {
    return dot(m.dissolve.xyz * inverseSqrt(dot(m.dissolve.xyz, m.dissolve.xyz)), pos) - m.dissolve.w;
}
#endif

#ifdef CP_PARTICLE
// particles.rs layout: the head ((record vec4 offset, DrawData slot) per draw, then the indirect args) and the records
// (2 vec4s per plain billboard, 4 per stretched / World-aligned / mesh particle)
struct ParticleRec {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
};
@group(0) @binding(15) var<storage, read> psys_head: array<u32>;
@group(0) @binding(16) var<storage, read> particle_recs: array<vec4<f32>>;

fn particle_record(di: u32, inst: u32) -> ParticleRec {
    let stride = u32(m.psys_d.y);
    let at = psys_head[2u * di] + inst * stride;
    var r: ParticleRec;
    r.a = particle_recs[at];
    r.b = particle_recs[at + 1u];
    if stride > 2u {
        r.c = particle_recs[at + 2u];
        r.d = particle_recs[at + 3u];
    }
    return r;
}

// The game builds particle geometry in world space on the CPU (unity_ObjectToWorld = identity), so the fog terms and
// the dither origin come from the expanded world vertex.
fn particle_vertex(v: VsIn, inst: u32) -> VsOut {
    var o: VsOut;
    let di = u32(m.psys_c.z);
    let slot = psys_head[2u * di + 1u];
    let d = draws[slot];
    let pr = particle_record(di, inst);
    let center = pr.a.xyz;
    let mode = m.psys_a.x;
    let align = m.psys_a.y;
    let cam_right = vec3(frame.view[0].x, frame.view[1].x, frame.view[2].x);
    let cam_up = vec3(frame.view[0].y, frame.view[1].y, frame.view[2].y);
    let cam_fwd = vec3(frame.view[0].z, frame.view[1].z, frame.view[2].z);
    let cam = frame.camera_pos.xyz;
    // texture sheet tile: frame 0 = the top-left tile, row-major; Unity uv from the bottom
    var tile = vec4(0.0, 0.0, 1.0, 1.0);
    let fr = pr.b.w;
    if fr >= 0.0 {
        let tx = max(m.psys_c.x, 1.0);
        let ty = max(m.psys_c.y, 1.0);
        let row = floor(fr / tx);
        let col = fr - row * tx;
        tile = vec4(col / tx, 1.0 - (row + 1.0) / ty, 1.0 / tx, 1.0 / ty);
    }
    let uvp = tile.xy + v.uv0 * tile.zw;
    var wp: vec3<f32>;
    if mode > 3.5 {
        // Mesh: the record's columns carry rotation and size; View and Facing turn it by the camera's rotation
        let lp = mat3x3<f32>(pr.b.xyz, pr.c.xyz, pr.d.xyz) * v.position;
        if align < 0.5 || (align > 2.5 && align < 3.5) {
            wp = center + cam_right * lp.x + cam_up * lp.y + cam_fwd * lp.z;
        } else {
            wp = center + lp;
        }
    } else {
        let sx = pr.b.x;
        let sy = pr.b.y;
        let cr = cos(pr.b.z);
        let sr = sin(pr.b.z);
        let cu = v.uv0.x;
        let cv = v.uv0.y;
        if mode < 0.5 && align < 0.5 {
            // View billboard: positive Unity rotation turns clockwise as the camera sees it; the size is clamped to
            // _Min / _MaxParticleSize × the viewport's world WIDTH at its depth (Camera::CalculateFarPlaneWorldSpaceLength)
            var depth = max(dot(center - cam, cam_fwd), 1e-3);
            if frame.ortho.w > 0.5 {
                depth = 1.0;
            }
            let pxw = 2.0 * depth / frame.proj.x;
            var sp = max(sy, m.psys_a.z * pxw);
            if m.psys_a.w > 0.0 {
                sp = min(sp, m.psys_a.w * pxw);
            }
            let ratio = select(1.0, sx / sy, sy != 0.0 && sx != 0.0);
            let lx = (cu - 0.5 + m.psys_b.x) * ratio;
            let ly = cv - 0.5 + m.psys_b.y;
            let off = vec2(lx * cr + ly * sr, -lx * sr + ly * cr) * sp;
            wp = center + cam_right * off.x + cam_up * off.y;
        } else {
            var right = vec3(1.0, 0.0, 0.0);
            var up = vec3(0.0, 1.0, 0.0);
            var w = sx;
            var h = sy;
            var ox = 0.0;
            if mode > 1.5 && mode < 2.5 {
                // Horizontal
                right = vec3(1.0, 0.0, 0.0);
                up = vec3(0.0, 0.0, 1.0);
            } else if mode > 2.5 {
                // Vertical: turned to the camera about world Y
                let t = to_camera(center);
                let l = max(length(t.xz), 1e-6);
                right = vec3(-t.z / l, 0.0, t.x / l);
                up = vec3(0.0, 1.0, 0.0);
            } else if mode > 0.5 {
                // Stretched: along the world velocity, facing the camera around it, the head at the particle
                let vv = pr.c.xyz;
                let speed = length(vv);
                let dir = select(cam_up, vv / max(speed, 1e-12), speed > 1e-6);
                let to_cam = normalize(to_camera(center));
                right = normalize(cross(to_cam, dir));
                up = dir;
                h = sy * m.psys_b.z + speed * m.psys_b.w;
                ox = -0.5 * h + 0.5 * sy;
            } else if align > 0.5 && align < 1.5 {
                // World: the particle's own rotation frame
                right = pr.c.xyz;
                up = pr.d.xyz;
            } else {
                // Facing (Local / Velocity billboards approximated by it)
                let f = normalize(to_camera(center));
                right = normalize(cross(f, cam_up));
                up = cross(right, f);
            }
            if mode < 0.5 && m.psys_a.w > 0.0 {
                // the max particle size: a fraction of the viewport WIDTH at its depth
                var depth = max(dot(center - cam, cam_fwd), 1e-3);
                if frame.ortho.w > 0.5 {
                    depth = 1.0;
                }
                let max_w = m.psys_a.w * 2.0 * depth / frame.proj.x;
                if h > max_w {
                    w *= max_w / h;
                    h = max_w;
                }
            }
            var lx = (cu - 0.5 + m.psys_b.x) * w;
            var ly = (cv - 0.5 + m.psys_b.y) * h + ox;
            if !(mode > 0.5 && mode < 1.5) {
                let rx = lx * cr + ly * sr;
                let ry = -lx * sr + ly * cr;
                lx = rx;
                ly = ry;
            }
            wp = center + right * lx + up * ly;
        }
    }
    let clip = frame.view_proj * vec4(wp, 1.0);
    let mode_t = m.pan2.w;
    let t = select(select(frame.time.x, frame.time.y, mode_t > 0.5), 0.0, mode_t > 1.5);
    let tc = t + m.pan2.z;
    o.uv = uvp * m.main_st.xy + m.main_st.zw + m.pan.xy * tc * m.main_st.xy;
    o.uv_mask = uvp * m.mask_st.xy + m.mask_st.zw + m.pan.zw * tc * m.mask_st.xy;
    o.uv_mask2 = uvp * m.mask2_st.xy + m.mask2_st.zw + m.pan2.xy * tc * m.mask2_st.xy;
    o.uv_ds = vec4(uvp * m.dist_st.xy + m.dist_st.zw + (m.dist.xy * tc) * m.dist_st.xy * 0.1, uvp * m.sec_st.xy + m.sec_st.zw + m.sec_pan.xy * tc * m.sec_st.xy);
    o.grad_v = fract(m.grad.y + m.grad.z * (tc * 0.05));
    // the particle's Color32 (linear with applyActiveColorSpace)
    o.color = unpack4x8unorm(bitcast<u32>(pr.a.w));
    o.clip = clip;
    o.world_pos = wp;
    o.sq_dist = fog_sq_dist(wp);
    // a particle always faces the viewer for VIEW_ALIGN_DISAPPEAR
    o.view_vec = from_camera(wp);
    o.view_normal = o.view_vec;
    o.draw = slot;
    o.noise = noise_coord(clip, vec2(0.0));
    o.eye = clip.w;
#ifdef CP_DISSOLVE
    // world space (billie's rain splashes vanish below world z _DissolveOffset whatever the system's transform)
    o.dissolve = dissolve_distance(wp);
#endif
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}
#endif

#ifdef CP_SOFT
// _CameraDepthTexture: this frame's soft-depth pass (main view only)
@group(0) @binding(17) var soft_depth: texture_depth_2d;
#endif

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
#ifdef CP_PARTICLE
    return particle_vertex(v, draw);
#else
    let d = draws[draw];
    var o: VsOut;
    // _Custom_Time: standard = _Time, song time = SongTimeToShaderWriter's _SongTime, freeze = 0; every pan runs on
    // t + _TimeOffset, scaled by its texture's tiling
    let mode = m.pan2.w;
    let t = select(select(frame.time.x, frame.time.y, mode > 0.5), 0.0, mode > 1.5);
    let tc = t + draw_fx(d, FX_TIME_OFFSET, d.fx.x, m.pan2.z);
    let main_st = select(m.main_st, d.vec4a, (u32(d.extra.w) & FX_MAIN_ST) != 0u);
    o.uv = v.uv0 * main_st.xy + main_st.zw + m.pan.xy * tc * main_st.xy;
#ifdef CP_FLIPBOOK
    {
        let cols = m.flipbook.x;
        let rows = m.flipbook.y;
        let nonloop = m.flipbook.z;
        let total = trunc(cols * rows);
        let loop_n = trunc(total - nonloop);
        let tt = tc - draw_fx(d, FX_START_TIME, d.fx2.w, m.flipbook2.x);
        let ft = m.flipbook.w * tt;
        // HLSL fmod: the remainder takes the dividend's sign
        let x = ft - nonloop;
        let sd = select(-loop_n, loop_n, loop_n * x >= -(loop_n * x));
        let frame = select(sd * fract(x / sd) + nonloop, ft, ft < total);
        let q = floor(frame) / cols;
        let col = select(-fract(abs(q)), fract(abs(q)), q >= -q) * cols;
        let row = rows - 1.0 - floor(frame / cols);
        o.uv = (vec2(col, row) + v.uv0) / vec2(cols, rows);
        let f = fract(frame);
#ifdef CP_FLIPBOOK_BLEND
        o.flip_w = vec4(max(1.0 - 3.0 * f, 0.0), max(1.0 - abs(3.0 * f - 1.0), 0.0), max(1.0 - abs(3.0 * f - 2.0), 0.0), max(3.0 * f - 2.0, 0.0));
#else
        o.flip_w = select(select(select(vec4(0.0, 0.0, 0.0, 1.0), vec4(0.0, 0.0, 1.0, 0.0), f < 0.75), vec4(0.0, 1.0, 0.0, 0.0), f < 0.5), vec4(1.0, 0.0, 0.0, 0.0), f < 0.25);
#endif
    }
#endif
#ifdef CP_MASK_UV2
    let uv_m = v.uv2;
#else
    let uv_m = v.uv0;
#endif
#ifdef CP_MASK2_UV2
    let uv_m2 = v.uv2;
#else
    let uv_m2 = v.uv0;
#endif
    o.uv_mask = uv_m * m.mask_st.xy + m.mask_st.zw + m.pan.zw * tc * m.mask_st.xy;
    o.uv_mask2 = uv_m2 * m.mask2_st.xy + m.mask2_st.zw + m.pan2.xy * tc * m.mask2_st.xy;
    o.uv_ds = vec4(v.uv0 * m.dist_st.xy + m.dist_st.zw + (m.dist.xy * tc) * m.dist_st.xy * 0.1, v.uv0 * m.sec_st.xy + m.sec_st.zw + m.sec_pan.xy * tc * m.sec_st.xy);
    o.grad_v = fract(m.grad.y + m.grad.z * (tc * 0.05));
    o.color = v.color;
#ifdef CP_COLOR_ARRAY
    // params: y = the array's first scene-store entry, z = _ColorsArrayOffset, w = the length (0: no
    // ColorArrayLightWithIds, every slot zero)
    let ca_n = i32(d.params.w);
    if ca_n > 0 {
        let ca_i = clamp(i32(floor(v.uv2.x * 10.0 + v.uv2.y + d.params.z + 0.5)), 0, ca_n - 1);
        o.array_color = scene.color_arrays[u32(d.params.y) + u32(ca_i)];
    } else {
        o.array_color = vec4(0.0);
    }
#endif
#ifdef CP_SPECTROGRAM
    {
        let band = u32(clamp(floor(v.uv3.x * 63.0), 0.0, 63.0));
        let s = scene.spectrum[band / 4u][band % 4u];
        let st = clamp((v.uv3.y - m.spec.y * s) / max(s - m.spec.y * s, 1e-6), 0.0, 1.0);
        let bright = max(m.spec.x, s * (st * st * (3.0 - 2.0 * st)) * 1.5) * select(0.0, 1.0, s >= v.uv3.y);
        o.color *= bright;
    }
#endif
    var p = v.position;
#ifdef CP_MESH_PACKING
    // vertices of another _MeshPackingId (the renderer's MaterialPropertyValuesSetter's, else the material's) collapse
    if abs(v.uv2.y - select(m.pixelate.z, d.params.x, d.params.x >= 0.0)) > 0.1 {
        p = vec3(0.0);
    }
#endif
#ifdef CP_DISPLACEMENT
    {
        let uv_d = v.uv0 * m.disp_st.xy + m.disp_st.zw + (tc * m.disp.xy) * m.disp_st.xy * m.disp.z;
        let dt = textureSampleLevel(disp_tex, disp_samp, uv_d, 0.0).xyz * 2.0 - 1.0;
        let tn = v.tangent.xyz;
        let dir = normalize(dt.x * tn + dt.y * cross(tn, v.normal) + dt.z * v.normal);
#ifdef CP_SPECTROGRAM_FULL
        // ftou: a negative index reads band 0
        let band = min(u32(max((v.uv3.x * d.params.y + d.params.z) * 63.0, 0.0)), 63u);
        let len = m.disp.w * scene.spectrum[band / 4u][band % 4u];
#else
        let len = m.disp.w;
#endif
        p += dir * (m.disp_axes.xyz * len);
    }
#endif
#ifdef CP_CURVE_Z
    {
        let ang = p.y / p.x;
        p = vec3(p.x * cos(ang), p.x * sin(ang), p.z);
    }
#endif
    var wp: vec3<f32>;
    var clip: vec4<f32>;
    // the fog inputs come from unity_ObjectToWorld · in_POSITION, also for the billboards
    let wp_obj = (d.world * vec4(p, 1.0)).xyz;
    let billboard = m.c.z;
    if billboard > 0.5 && billboard < 1.5 {
        // _BILLBOARD_FULL: offset in view space by in_POSITION · _BillboardScale, without the object's scale
        let origin = (d.world * vec4(0.0, 0.0, 0.0, 1.0)).xyz;
        let c = frame.view * vec4(origin, 1.0);
        let mv = vec4(c.xy + p.xy * m.c.w, c.z, 1.0);
        clip = frame.view_proj * (inverse_view(mv));
        wp = wp_obj;
    } else if billboard > 2.5 {
        // _BILLBOARD_CAMERA_FACING, in view space
        let origin = (d.world * vec4(0.0, 0.0, 0.0, 1.0)).xyz;
        let ov = (frame.view * vec4(origin, 1.0)).xyz;
        // the camera-to-origin direction; an orthographic view's is its forward axis
        var od = ov;
        if frame.ortho.w > 0.5 {
            od = vec3(0.0, 0.0, 1.0);
        }
        let right = vec3(od.z, 0.0, -od.x) * inverseSqrt(max(od.z * od.z + od.x * od.x, 1e-12));
        let up = normalize(cross(right, od));
        let mv = vec4(ov + (right * p.x + up * p.y) * m.c.w, 1.0);
        clip = frame.view_proj * (inverse_view(mv));
        wp = wp_obj;
    } else if billboard > 1.5 {
        // _BILLBOARD_Y_AXIS: turned about the OBJECT's Y axis toward the object-space camera, then the whole
        // unity_ObjectToWorld (no _BillboardScale), so a parent's rotation tilts the axis
        let a = d.world[0].xyz;
        let b = d.world[1].xyz;
        let c = d.world[2].xyz;
        let rel = to_camera(d.world[3].xyz);
        let det = dot(a, cross(b, c));
        let cam = vec2(dot(cross(b, c), rel), dot(cross(a, b), rel)) / det;
        let dl = length(cam);
        let n = select(vec2(0.0, 1.0), cam / dl, dl > 1e-6);
        wp = (d.world * vec4(-n.y * p.x - n.x * p.z, p.y, n.x * p.x - n.y * p.z, 1.0)).xyz;
        clip = frame.view_proj * vec4(wp, 1.0);
    } else {
        wp = wp_obj;
        clip = frame.view_proj * vec4(wp, 1.0);
    }
    o.clip = clip;
    o.world_pos = wp;
    o.sq_dist = fog_sq_dist(wp_obj);
    // VIEW_ALIGN_DISAPPEAR: unnormalized, normalized per pixel; a billboard always faces the viewer
    o.view_vec = from_camera(wp);
    o.view_normal = select((d.world * vec4(v.normal, 0.0)).xyz, o.view_vec, billboard > 0.5);
    o.draw = draw;
    o.noise = noise_coord(clip, d.world[3].xy);
    o.eye = clip.w;
#ifdef CP_DISSOLVE
    let space = m.dissolve2.z;
    o.dissolve = dissolve_distance(select(select(v.position, wp_obj, space > 0.5), wp_obj - d.world[3].xyz, space > 1.5));
#endif
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
#endif
}

// view space -> world space (the view matrix is rigid)
fn inverse_view(mv: vec4<f32>) -> vec4<f32> {
    let r = mat3x3<f32>(frame.view[0].xyz, frame.view[1].xyz, frame.view[2].xyz);
    let rt = transpose(r);
    return vec4(rt * (mv.xyz - frame.view[3].xyz), 1.0);
}

// Mask layer blend: Multiply, Add, Masked Add. a_base: the non-texture alpha factors that multiply the texture alpha.
fn apply_mask(a: f32, a_base: f32, t: vec4<f32>, red_is_alpha: f32, blend: f32, strength: f32) -> f32 {
    let mv = select(t.a, t.r, red_is_alpha > 0.5);
    if blend < 0.5 {
        return a * mix(1.0, mv, strength);
    }
    if blend < 1.5 {
        return a + mv * strength * a_base;
    }
    return a + mv * strength * a;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let dd = draws[i.draw];
    // the block's _Color, or a SpriteRenderer color: an 8-bit vertex color multiplied onto the material's _Color
    var cbase = draw_prop(dd, PROP_COLOR, m.color);
    let sprite = draw_prop(dd, PROP_SPRITE_COLOR, vec4(-1.0));
    if sprite.a >= 0.0 {
        cbase = m.color * sprite;
    }
    var rgb = cbase.rgb;
    var a = cbase.a;
#ifdef CP_SECONDARY_COLOR
    {
        let sec = draw_prop(dd, PROP_SECONDARY_COLOR, m.sec_color);
        let s = clamp(textureSample(sec_tex, sec_samp, i.uv_ds.zw).r, 0.0, 1.0);
        rgb = mix(rgb, sec.rgb, s);
        a = max(a, sec.a);
    }
#endif
#ifdef CP_COLOR_ARRAY
    // the COLOR_ARRAY variant has no _Color rgb term
    rgb = i.array_color.rgb;
    a *= i.array_color.a;
#endif
#ifdef CP_SPECTROGRAM
    rgb *= i.color.rgb;
    a *= i.color.a;
#endif
    if m.b.z > 0.5 {
        var va = select(i.color.a, i.color.r, m.c.y > 0.5);
        if m.c.x > 0.5 {
            va *= va;
        }
        let ch = m.b.w;
        if ch < 0.5 {
            rgb *= i.color.rgb;
            a *= va;
        } else if ch < 1.5 {
            a *= va;
        } else {
            rgb *= i.color.rgb;
        }
    }
#ifdef CP_SOFT
    if frame.soft.x > 0.5 {
        let zd = textureLoad(soft_depth, vec2<i32>(i.clip.xy), 0);
        let scene_eye = frame.soft.z / max(zd - frame.soft.y, 1e-30);
        a *= clamp((scene_eye - i.eye) * m.psys_d.x, 0.0, 1.0);
    }
#endif
    let a_base = a;
    var uv_t = i.uv;
#ifdef CP_DISTORTION
    {
        // the game adds offset·2 − 1; the −1 is an identity under the repeat wrap
        let dk = textureSample(dist_tex, dist_samp, i.uv_ds.xy).xy * (m.dist.z * 0.1) * m.dist_axes.xy;
        uv_t += 2.0 * dk;
    }
#endif
#ifdef CP_CUSTOM_WRAP
    {
        // CUSTOM_WRAPPING: copies repeat with a blank gap past 1 (the clamped edge); +10W keeps frac positive
        let pad = select(m.custom.xy, dd.fx2.xy, (u32(dd.extra.w) & FX_CUSTOM_PADDING) != 0u);
        let ww = vec2(1.0) + pad;
        uv_t = ww * fract((uv_t + 10.0 * ww) / ww);
    }
#endif
#ifdef CP_PIXELATE
    uv_t = floor(uv_t * m.pixelate.xy) / m.pixelate.xy;
#endif
    let t = textureSampleBias(main_tex, main_samp, uv_t, m.custom.z);
#ifdef CP_LAYERS
    let mt = textureSample(mask_tex, mask_samp, i.uv_mask);
    let m2t = textureSample(mask2_tex, mask2_samp, i.uv_mask2);
#endif
    if m.a.w > 0.5 {
#ifdef CP_FLIPBOOK
        // the tile's channels are the sub-frames (no TEXTURE_COLOR rgb term)
        a *= dot(t, i.flip_w);
#else
        // TEXTURE_COLOR wins over the red alpha channel
        if m.b.x > 0.5 {
            rgb *= t.rgb;
        }
        a *= select(t.a, t.r, m.b.x < 0.5 && m.b.y > 0.5 && m.b.y < 1.5);
#endif
    }
#ifdef CP_ALPHA_CLIP
    // _CUTOUTTYPE_ALPHA_CLIP tests the raw texture alpha × _Color.a, before the multiplier / mask / fog stages
    let clipped = m.f.w >= 0.0 && a < m.f.w;
#endif
#ifdef CP_LAYERS
    if m.mask.x > 0.5 {
        a = apply_mask(a, a_base, mt, m.mask.y, m.mask.z, draw_fx(dd, FX_MASK_STRENGTH, dd.fx.y, m.mask.w));
    }
    if m.mask2.x > 0.5 {
        a = apply_mask(a, a_base, m2t, m.mask2.y, m.mask2.z, m.mask2.w);
    }
    // COLOR_GRADIENT: U = the accumulated brightness (before the dissolve, _AlphaMultiplier and fog), V = the palette row
    let g = textureSample(grad_tex, grad_samp, vec2(clamp(a, 0.0, 1.0), i.grad_v));
    if m.grad.x > 0.5 {
        rgb *= g.rgb;
        if m.grad.w > 0.5 {
            a *= g.a;
        }
    }
#endif
#ifdef CP_DISSOLVE
    a *= clamp(i.dissolve * select(1.0, -1.0, m.dissolve2.y > 0.5) * m.dissolve2.x + 0.5, 0.0, 1.0);
#endif
    a *= m.a.y;
    if m.view_align.x > 0.5 {
        var dv = abs(dot(normalize(i.view_normal), normalize(i.view_vec)));
        if m.view_align.w > 0.5 {
            dv *= dv;
        }
        a *= min(dv * m.view_align.y + m.view_align.z + select(0.0, 1.0, m.view_align.y < 0.0), 1.0);
    }
    // BloomFog applies inside the bloom pre-pass too (EnableBloomFog runs before the non-light passes)
    let fog_type = m.d.x;
    var clarity = 1.0;
    if fog_type > 0.5 && fog_enabled() {
        let dist_term = max(0.0, max(0.0, (i.sq_dist - m.d.z) * m.d.y - frame.fog.y) * frame.fog.x);
        clarity = 1.0 / (1.0 + dist_term);
        if m.d.w > 0.5 {
            clarity *= height_fog(i.world_pos.y, m.e.x, m.e.y);
        }
    }
    // SQUARE_ALPHA; no other clamp
    var a_out = select(a, clamp(a, 0.0, 1.0) * a, m.a.z > 0.5);
    // ALPHA and COLOR fog multiply the clarity once on the final alpha; LERP does not fade the coverage
    if fog_type > 0.5 && fog_type < 2.5 {
        a_out *= clarity;
    }
    var c_base = rgb * m.a.x;
    // NOISE_DITHERING joins the base color before the x alpha (and after the fog color term)
    let dither = vec3(blue_noise_dither(i.noise) * m.f.z);
    if fog_type < 1.5 {
        c_base += dither;
    }
    var c = c_base * a_out;
    var wb_lerp = 0.0;
    if m.e.z > 0.5 {
        // _WHITEBOOSTTYPE_ALWAYS; with LERP fog linear in x, added after the lerp
        let wb_x = max((a_out * m.e.w - m.f.x) / max(1.0 - m.f.x, 1e-4), 0.0);
        if fog_type > 2.5 {
            wb_lerp = clarity * wb_x * frame.misc.y - frame.misc.z;
        } else {
            c = clamp(c + vec3(wb_x * wb_x * frame.misc.y - frame.misc.z), vec3(0.0), vec3(1.0));
        }
    }
    if in_prepass() {
        // the non-light passes bind _blackTexture: COLOR fog multiplies by black, LERP fades to black
        if fog_type > 1.5 {
            c = select(c * clarity, vec3(0.0), fog_type < 2.5) + dither * a_out;
        }
    } else if fog_type > 1.5 {
        // COLOR: × the fog buffer; LERP: the unpremultiplied color toward the haze, then × alpha
        let haze = select(vec3(0.0), fog_color(i.clip.xy), fog_enabled());
        if fog_type < 2.5 {
            c *= haze;
        } else {
            c = mix(c, haze * a_out, 1.0 - clarity);
        }
        c += dither * a_out;
    }
    if fog_type > 2.5 && m.e.z > 0.5 {
        c = clamp(c + vec3(wb_lerp), vec3(0.0), vec3(1.0));
    }
#ifdef CP_ALPHA_CLIP
    if clipped {
        discard;
    }
#endif
    // _BloomMultiplier scales the bloom-mask alpha only
    return vec4(c, a_out * m.f.y);
}
