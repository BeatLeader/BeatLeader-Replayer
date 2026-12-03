//! "The Cube" (GridEnvironment) Motion Presets: TextureProcessor3D, the kernels' math from its
//! TextureProcessor3DGenerator / WriteTextures compute shaders.
//!
//! Four channels (A-D), each one of twelve parametric kernels over a rows x columns x depth grid, saturated into
//! per-channel 3D textures and packed by WriteTextures (Point, Clamp) into one RGBA volume: the grid cubes'
//! `_LookupTexture3D`. The grid is tiny (6³), so the kernels run on the CPU, in f32 like the GPU. Time = `_SongTime.y`
//! (the song time). The light show drives the preset index and parameters (`lights` `MotionPresetsRt`).

use serde_json::Value;

/// TextureProcessor3D.ComputeKernel's count (the setters clamp to the last).
pub const KERNEL_COUNT: i32 = 12;

/// TextureProcessor3D.ChannelParams.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Channel {
    pub kernel: i32,
    pub texture: i32,
    pub speed: f32,
    pub spatial_scale: f32,
    pub phase: f32,
    pub param1: f32,
    pub param2: f32,
    pub output_offset: f32,
}

/// TextureProcessor3D.MotionPreset: channels A, B, C, D.
pub type Preset = [Channel; 4];

/// One of `_inputTextures` (the kernels read `.x`): the red channel in [0, 1], Unity row order (row 0 = v 0), with the
/// texture's sampler.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputTexture {
    pub width: usize,
    pub height: usize,
    pub red: Vec<f32>,
    pub bilinear: bool,
    pub clamp_u: bool,
    pub clamp_v: bool,
}

/// A TextureProcessor3D component (the exporter's `extras.tp3d`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextureProcessor3D {
    pub rows: usize,
    pub columns: usize,
    pub depth: usize,
    /// `_presetArray`.
    pub presets: Vec<Preset>,
    /// `_activePresetIndex`.
    pub active_preset: usize,
    /// `_inputTextures` (None: not in the pack; the texture kernels read 0 from it).
    pub inputs: Vec<Option<InputTexture>>,
}

fn f32v(v: &Value, d: f32) -> f32 {
    v.as_f64().map_or(d, |x| x as f32)
}

impl Channel {
    fn from_tag(c: &Value) -> Channel {
        Channel {
            kernel: c["kernel"].as_i64().unwrap_or(0) as i32,
            texture: c["tex"].as_i64().unwrap_or(0) as i32,
            speed: f32v(&c["speed"], 0.0),
            spatial_scale: f32v(&c["scale"], 0.0),
            phase: f32v(&c["phase"], 0.0),
            param1: f32v(&c["p1"], 0.0),
            param2: f32v(&c["p2"], 0.0),
            output_offset: f32v(&c["off"], 0.0),
        }
    }
}

impl InputTexture {
    /// From the pack's `inputData` record: {width, height, red: [bytes], filter, wrapU, wrapV} (Unity's FilterMode /
    /// TextureWrapMode enums).
    pub fn from_tag(t: &Value) -> Option<InputTexture> {
        let (width, height) = (t["width"].as_u64()? as usize, t["height"].as_u64()? as usize);
        let red: Vec<f32> = t["red"].as_array()?.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32 / 255.0).collect();
        (red.len() == width * height && width > 0 && height > 0).then_some(InputTexture {
            width,
            height,
            red,
            bilinear: t["filter"].as_i64().unwrap_or(0) != 0,
            clamp_u: t["wrapU"].as_i64().unwrap_or(0) == 1,
            clamp_v: t["wrapV"].as_i64().unwrap_or(0) == 1,
        })
    }

    fn texel(&self, x: i64, y: i64) -> f32 {
        let wrap = |i: i64, n: usize, clamp: bool| if clamp { i.clamp(0, n as i64 - 1) as usize } else { i.rem_euclid(n as i64) as usize };
        self.red[wrap(y, self.height, self.clamp_v) * self.width + wrap(x, self.width, self.clamp_u)]
    }

    /// SampleLevel(uv, 0).x with the texture's sampler.
    fn sample(&self, u: f32, v: f32) -> f32 {
        let (x, y) = (u * self.width as f32, v * self.height as f32);
        if !self.bilinear {
            return self.texel(x.floor() as i64, y.floor() as i64);
        }
        let (x, y) = (x - 0.5, y - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let a = self.texel(x0, y0) + fx * (self.texel(x0 + 1, y0) - self.texel(x0, y0));
        let b = self.texel(x0, y0 + 1) + fx * (self.texel(x0 + 1, y0 + 1) - self.texel(x0, y0 + 1));
        a + fy * (b - a)
    }
}

/// HLSL saturate (NaN -> 0).
fn sat(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

fn frac(v: f32) -> f32 {
    v - v.floor()
}

/// The kernels' direction from (param1, param2): (sin(π p1) cos(π/2 p2), sin(π/2 p2), cos(π p1) cos(π/2 p2)) with the
/// compiled constants.
fn direction(p1: f32, p2: f32) -> [f32; 3] {
    let (a, b) = (3.14159012 * p1, 1.57079506 * p2);
    let cb = b.cos();
    [a.sin() * cb, b.sin(), a.cos() * cb]
}

/// The PerlinNoise3D kernel's lattice hash: f = frac(cell · 0.1031), h = frac(Π(f · dot(f, (17.13, 17.31, 17.97)))).
fn hash3(c: [f32; 3]) -> f32 {
    let f = [frac(c[0] * 0.103100002), frac(c[1] * 0.103100002), frac(c[2] * 0.103100002)];
    let d = f[0] * 17.1299992 + f[1] * 17.3099995 + f[2] * 17.9699993;
    frac((f[0] * d) * (f[1] * d) * (f[2] * d))
}

/// Trilinear value noise with smoothstep weights over `hash3`.
fn value_noise(p: [f32; 3]) -> f32 {
    let c = [p[0].floor(), p[1].floor(), p[2].floor()];
    let w = |i: usize| {
        let f = p[i] - c[i];
        f * f * (3.0 - 2.0 * f)
    };
    let (wx, wy, wz) = (w(0), w(1), w(2));
    let h = |dx: f32, dy: f32, dz: f32| hash3([c[0] + dx, c[1] + dy, c[2] + dz]);
    let x00 = h(0.0, 0.0, 0.0) + wx * (h(1.0, 0.0, 0.0) - h(0.0, 0.0, 0.0));
    let x10 = h(0.0, 1.0, 0.0) + wx * (h(1.0, 1.0, 0.0) - h(0.0, 1.0, 0.0));
    let x01 = h(0.0, 0.0, 1.0) + wx * (h(1.0, 0.0, 1.0) - h(0.0, 0.0, 1.0));
    let x11 = h(0.0, 1.0, 1.0) + wx * (h(1.0, 1.0, 1.0) - h(0.0, 1.0, 1.0));
    let y0 = x00 + wy * (x10 - x00);
    let y1 = x01 + wy * (x11 - x01);
    y0 + wz * (y1 - y0)
}

/// WaveRipple / RectRipple's shared tail: the ring envelope (a smoothstep rise of width 0.7·p2 ending at 0.7·phase, a
/// smoothstep fall of width 0.7·p1 from 0.7·phase) times the radial wave.
fn ripple(c: &Channel, r: f32, t: f32) -> f32 {
    let rise0 = c.phase * 0.699999988 - 0.699999988 * c.param2;
    let s1 = sat((r - rise0) * (1.0 / (c.phase * 0.699999988 - rise0)));
    let s1 = s1 * s1 * (3.0 - 2.0 * s1);
    let s2 = sat((r - c.phase * 0.699999988) * (1.0 / (0.699999988 * c.param1)));
    let s2 = 1.0 - s2 * s2 * (3.0 - 2.0 * s2);
    sat(s1 * s2 * (c.spatial_scale * r * 12.5600004 + t * c.speed).cos() * 0.5 + c.output_offset + 0.5)
}

impl TextureProcessor3D {
    /// From the exporter's `extras.tp3d` tag ({rows, cols, depth, activePreset, presets: [{a, b, c, d}], inputData}).
    pub fn from_tag(tag: &Value) -> Option<TextureProcessor3D> {
        let dim = |k: &str| tag[k].as_u64().map(|v| v as usize).filter(|&v| v > 0);
        let presets = tag["presets"]
            .as_array()?
            .iter()
            .map(|p| [Channel::from_tag(&p["a"]), Channel::from_tag(&p["b"]), Channel::from_tag(&p["c"]), Channel::from_tag(&p["d"])])
            .collect();
        let n_inputs = tag["inputTextures"].as_array().map_or(0, |a| a.len());
        let data = tag["inputData"].as_array();
        Some(TextureProcessor3D {
            rows: dim("rows")?,
            columns: dim("cols")?,
            depth: dim("depth")?,
            presets,
            active_preset: tag["activePreset"].as_u64().unwrap_or(0) as usize,
            inputs: (0..n_inputs).map(|i| data.and_then(|d| d.get(i)).and_then(InputTexture::from_tag)).collect(),
        })
    }

    pub fn cells(&self) -> usize {
        self.rows * self.columns * self.depth
    }

    fn input(&self, index: i32) -> Option<&InputTexture> {
        // _inputTextures[Math.Abs(index) % length]
        let n = self.inputs.len();
        (n > 0).then(|| self.inputs[index.unsigned_abs() as usize % n].as_ref()).flatten()
    }

    fn sample(&self, index: i32, u: f32, v: f32) -> f32 {
        self.input(index).map_or(0.0, |t| t.sample(u, v))
    }

    /// One channel's kernel at cell (x, y, z) at song time `t` (the saturated value its texture stores).
    pub fn kernel(&self, c: &Channel, x: usize, y: usize, z: usize, t: f32) -> f32 {
        let (rows, cols, depth) = (self.rows as f32, self.columns as f32, self.depth as f32);
        let u = (x as f32 + 0.5) / rows;
        let v = (y as f32 + 0.5) / cols;
        let w = (z as f32 + 0.5) / depth;
        match c.kernel.clamp(0, KERNEL_COUNT - 1) {
            // Constant
            0 => sat(c.output_offset * 0.5 + 0.5),
            // Texture: the 2D stamp zoomed around the centre + (p1, p2), 0 outside; speed pulls toward the inverse
            1 => {
                let zoom = (-0.332192808 * c.spatial_scale).exp2();
                let su = (u + c.param1 - 0.5) * zoom + 0.5;
                let sv = (v + c.param2 - 0.5) * zoom + 0.5;
                let s = if su >= 0.0 && sv >= 0.0 && 1.0 >= su && 1.0 >= sv { self.sample(c.texture, su, sv) } else { 0.0 };
                sat((0.100000001 * c.speed).abs() * (s * -2.0 + 1.0) + s + c.output_offset)
            }
            // PlanarWave: cos(scale·(phase + dot(p, dir))·4π + t·speed)
            2 => {
                let d = direction(c.param1, c.param2);
                let dd = u * d[0] + v * d[1] + w * d[2];
                sat((c.spatial_scale * (c.phase + dd) * 12.5663605 + t * c.speed).cos() * 0.5 + c.output_offset + 0.5)
            }
            // CylindricalWave: the distance from the axis through the volume's centre
            3 => {
                let d = direction(c.param1, c.param2);
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                let d = [d[0] / l, d[1] / l, d[2] / l];
                let p = [u - 0.5, v - 0.5, w - 0.5];
                let along = p[0] * d[0] + p[1] * d[1] + p[2] * d[2];
                let r = [p[0] - along * d[0], p[1] - along * d[1], p[2] - along * d[2]];
                let dist = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
                sat((c.spatial_scale * (c.phase + dist) * 12.5663605 + t * c.speed).cos() * 0.5 + c.output_offset + 0.5)
            }
            // SphericalWave: the distance from (p1·0.5 + 0.5, p2·0.5 + 0.5, 0.5)
            4 => {
                let p = [u - (c.param1 * 0.5 + 0.5), v - (c.param2 * 0.5 + 0.5), w - 0.5];
                let dist = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
                sat((c.spatial_scale * (c.phase + dist) * 12.5600004 + t * c.speed).cos() * 0.5 + c.output_offset + 0.5)
            }
            // PerlinNoise3D: a field panning with time at p·1.5 times a static one at p·scale
            5 => {
                let a = value_noise([u * 1.5 + (0.699999988 * t).sin(), v * 1.5 + (0.699999988 * t).cos(), w * 1.5 + (0.349999994 * t).sin()]);
                let b = value_noise([u * c.spatial_scale, v * c.spatial_scale, w * c.spatial_scale]);
                sat(b * a * 0.5 + c.output_offset + 0.5)
            }
            // Ramp3D: the signed plane distance in ±1 space over the scale; speed pulls toward 0.5
            6 => {
                let d = direction(c.param1, c.param2);
                let dd = (u * 2.0 - 1.0) * d[0] + (v * 2.0 - 1.0) * d[1] + (w * 2.0 - 1.0) * d[2] - c.phase * 1.73204994;
                let s = (dd / (9.99999975e-06 + c.spatial_scale)) * 0.5 + 0.5;
                let m = (0.100000001 * c.speed).abs();
                sat(s * (-m * 0.5 + 1.0) + 0.5 * m + c.output_offset)
            }
            // SplitPlane: a smoothstep edge of width 0.2·scale at the plane
            7 => {
                let d = direction(c.param1, c.param2);
                let dd = (u * 2.0 - 1.0) * d[0] + (v * 2.0 - 1.0) * d[1] + (w * 2.0 - 1.0) * d[2] - c.phase * 1.73204994 + c.spatial_scale * 0.100000001;
                let s = sat(dd * (1.0 / (0.200000003 * c.spatial_scale)));
                let s = s * s * (3.0 - 2.0 * s);
                let m = (0.100000001 * c.speed).abs();
                sat(s * (-m * 0.5 + 1.0) + 0.5 * m + c.output_offset)
            }
            // WaveRipple: the ring around (0.49, 0.49, 0.49)
            8 => {
                let p = [x as f32 / rows + 0.5 / rows - 0.49000001, y as f32 / cols + 0.5 / cols - 0.49000001, z as f32 / depth + 0.5 / depth - 0.49000001];
                ripple(c, (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt(), t)
            }
            // RectRipple: |u − 0.49| in the side triangles (u < v <= 1 − u), |v − 0.49| elsewhere
            9 => {
                let (u, v) = (x as f32 / rows + 0.5 / rows, y as f32 / cols + 0.5 / cols);
                let side = 1.0 - u >= v && !(u >= v);
                ripple(c, if side { (u - 0.49000001).abs() } else { (v - 0.49000001).abs() }, t)
            }
            // TextureMaskMult: the stamp on the xy, xz and yz planes, attenuating
            10 => {
                let a = (0.100000001 * c.speed).abs() * (self.sample(c.texture, u, v) - 1.0) + 1.0;
                let b = (0.100000001 * c.spatial_scale).abs() * (self.sample(c.texture, u, w) - 1.0) + 1.0;
                let g = c.param1.abs() * (self.sample(c.texture, v, w) - 1.0) + 1.0;
                sat(sat(a * b * g) + c.output_offset)
            }
            // TextureMaskAdd: the same three samples, summed
            _ => {
                let s = (0.100000001 * c.speed).abs() * self.sample(c.texture, u, v) + (0.100000001 * c.spatial_scale).abs() * self.sample(c.texture, u, w);
                sat(sat(c.param1.abs() * self.sample(c.texture, v, w) + s) + c.output_offset)
            }
        }
    }

    /// AnimateTextures for `preset` at song time `t`: rgba = channels A-D per cell, x fastest, then y, then z. Without
    /// input textures AnimateTextures returns early (`_textureArrayLength == 0`): `out` keeps what it held.
    pub fn animate(&self, preset: &Preset, t: f32, out: &mut [[f32; 4]]) {
        if self.inputs.is_empty() {
            return;
        }
        let mut i = 0;
        for z in 0..self.depth {
            for y in 0..self.columns {
                for x in 0..self.rows {
                    if let Some(o) = out.get_mut(i) {
                        *o = [0, 1, 2, 3].map(|k| self.kernel(&preset[k], x, y, z, t));
                    }
                    i += 1;
                }
            }
        }
    }
}

/// FloatTextureProcessor3DParameterEffectTarget: writes one TextureProcessor3DParameter of a channel; the kernel is
/// RoundToInt(|f|) clamped to the enum, the texture index (int)|f|.
pub fn set_parameter(c: &mut Channel, parameter: i32, f: f32) {
    match parameter {
        0 => c.kernel = round_to_int(f.abs()).clamp(0, KERNEL_COUNT - 1),
        1 => c.texture = f.abs() as i32,
        2 => c.speed = f,
        3 => c.spatial_scale = f,
        4 => c.phase = f,
        5 => c.param1 = f,
        6 => c.param2 = f,
        7 => c.output_offset = f,
        _ => {}
    }
}

/// Mathf.RoundToInt: round half to even.
pub fn round_to_int(f: f32) -> i32 {
    f.round_ties_even() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tp() -> TextureProcessor3D {
        TextureProcessor3D { rows: 6, columns: 6, depth: 6, presets: vec![[Channel::default(); 4]], active_preset: 0, inputs: vec![None] }
    }

    #[test]
    fn constant_and_saturate() {
        let p = tp();
        let c = Channel { output_offset: 1.0, ..Default::default() };
        assert_eq!(p.kernel(&c, 0, 0, 0, 0.0), 1.0);
        let c = Channel { output_offset: -0.5, ..Default::default() };
        assert_eq!(p.kernel(&c, 0, 0, 0, 0.0), 0.25);
        // a zero-width ripple: 0 · inf = NaN saturates to 0, the envelope is closed
        let c = Channel { kernel: 8, ..Default::default() };
        assert_eq!(p.kernel(&c, 3, 3, 3, 1.0), 0.5);
    }

    #[test]
    fn planar_wave_phase() {
        // dir (0, 0, 1) (p1 = p2 = 0): cos(scale·(phase + w)·4π + t·speed)·0.5 + 0.5
        let p = tp();
        let c = Channel { kernel: 2, spatial_scale: 1.0, speed: 2.0, ..Default::default() };
        let w = 2.5f32 / 6.0;
        let want = ((w * 12.5663605 + 0.5 * 2.0).cos() * 0.5 + 0.5).clamp(0.0, 1.0);
        assert!((p.kernel(&c, 1, 4, 2, 0.5) - want).abs() < 1e-6);
    }

    #[test]
    fn round_half_even() {
        assert_eq!(round_to_int(2.5), 2);
        assert_eq!(round_to_int(3.5), 4);
        assert_eq!(round_to_int(-2.5), -2);
        assert_eq!(round_to_int(2.4), 2);
    }

    #[test]
    fn input_texture_point_repeat() {
        let t = InputTexture { width: 2, height: 2, red: vec![0.0, 0.25, 0.5, 1.0], bilinear: false, clamp_u: false, clamp_v: false };
        assert_eq!(t.sample(0.75, 0.25), 0.25);
        assert_eq!(t.sample(0.25, 0.75), 0.5);
        assert_eq!(t.sample(1.25, 0.75), 0.5);
    }
}
