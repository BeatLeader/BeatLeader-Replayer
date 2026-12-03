//! The classic environment pack: the JS player's A-Frame stage as a `.bsenv` pack the engine loads like a game
//! environment, driven by the same light show. Built from the JS player's MIT-licensed assets in `assets/`.
//!
//!   bsr-classic [--out web/assets/classic.bsenv.gz] [--assets crates/bsr-classic/assets]
//!
//! The composition follows the JS player's stage.html, twister.js, audio-columns.js and stage-lasers.js; the looks are
//! ported in bsr-engine shaders/classic.wgsl. The stage is split by the stage shaders' atlas masks; the sky (u < 0.5)
//! is left out (its atlas half is fully transparent). The light show's data is in the game's form: switches for event
//! types 0-4 on light ids 1-5 with the JS transitions, laser spins on events 12 / 13, the twister on ring events 8 / 9.

use bsr_pack::{tag, Material, Mesh, Meta, Node, Primitive, TexelFormat, Texture, TextureLevel, Writer, VERTEX_STRIDE};
use glam::{EulerRot, Quat, Vec2, Vec3};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

/// In three.js space (right-handed, -Z forward, counter-clockwise front faces).
#[derive(Clone, Copy)]
struct Vert {
    p: Vec3,
    n: Vec3,
    uv: Vec2,
    /// The audio columns' band and side.
    uv1: Vec2,
    /// The atlas texel sampled at full size (the twister, the columns).
    color: [u8; 4],
}

type Tri = [Vert; 3];

/// Polygons fanned; normals from the file or flat.
fn read_obj(path: &Path) -> Vec<Tri> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut v, mut vt, mut vn) = (Vec::new(), Vec::new(), Vec::new());
    let mut tris = Vec::new();
    let num = |s: &str| s.parse::<f32>().unwrap_or_else(|e| panic!("{}: {s}: {e}", path.display()));
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => v.push(Vec3::new(num(it.next().unwrap()), num(it.next().unwrap()), num(it.next().unwrap()))),
            Some("vt") => vt.push(Vec2::new(num(it.next().unwrap()), num(it.next().unwrap()))),
            Some("vn") => vn.push(Vec3::new(num(it.next().unwrap()), num(it.next().unwrap()), num(it.next().unwrap()))),
            Some("f") => {
                let corners: Vec<(usize, Option<usize>, Option<usize>)> = it
                    .map(|c| {
                        let mut s = c.split('/');
                        let i = |x: Option<&str>| x.filter(|x| !x.is_empty()).map(|x| x.parse::<usize>().unwrap() - 1);
                        (i(s.next()).unwrap(), i(s.next()), i(s.next()))
                    })
                    .collect();
                for k in 1..corners.len() - 1 {
                    let c = [corners[0], corners[k], corners[k + 1]];
                    let flat = (v[c[1].0] - v[c[0].0]).cross(v[c[2].0] - v[c[0].0]).normalize_or_zero();
                    tris.push(c.map(|(pi, ti, ni)| Vert { p: v[pi], n: ni.map_or(flat, |n| vn[n]), uv: ti.map_or(Vec2::ZERO, |t| vt[t]), uv1: Vec2::ZERO, color: [255; 4] }));
                }
            }
            _ => {}
        }
    }
    tris
}

/// stageNormal.js's atlas masks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum NormalRegion {
    Sky,
    Backglow,
    Plain,
}

fn normal_region(uv: Vec2) -> NormalRegion {
    if uv.x < 0.5 {
        NormalRegion::Sky
    } else if uv.x < 0.75 && uv.y >= 0.5 {
        NormalRegion::Backglow
    } else {
        NormalRegion::Plain
    }
}

/// stageAdditive.js's atlas masks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AdditiveRegion {
    Tunnel,
    Floor,
    LeftLaser,
    RightLaser,
    TextGlow,
    Plain,
}

fn additive_region(uv: Vec2) -> AdditiveRegion {
    let (u, v) = (uv.x, uv.y);
    if (0.87..0.935).contains(&u) && (0.5..0.75).contains(&v) {
        AdditiveRegion::Tunnel
    } else if u >= 0.935 && (0.5..0.75).contains(&v) {
        AdditiveRegion::Floor
    } else if (0.5..0.625).contains(&u) && v < 0.5 {
        AdditiveRegion::LeftLaser
    } else if (0.625..0.75).contains(&u) && v < 0.5 {
        AdditiveRegion::RightLaser
    } else if (0.87..0.935).contains(&u) && (0.25..0.5).contains(&v) {
        AdditiveRegion::TextGlow
    } else {
        AdditiveRegion::Plain
    }
}

/// Regions go by the UV centroid (the JS masks are per fragment; only the tunnel neon's transparent margin reaches
/// over its mask's edge).
fn centroid(t: &Tri) -> Vec2 {
    (t[0].uv + t[1].uv + t[2].uv) / 3.0
}

/// UVs into the atlas' right half.
fn atlas_uv(tris: &mut [Tri]) {
    for t in tris {
        for c in t.iter_mut() {
            c.uv.x = (c.uv.x - 0.5) * 2.0;
        }
    }
}

/// The full-size atlas as WebGL samples it bilinear at mip 0 (three.js flips the image: v = 0 is the bottom row).
fn atlas_texel(atlas: &image::RgbaImage, uv: Vec2) -> [u8; 4] {
    let (w, h) = (atlas.width() as i64, atlas.height() as i64);
    let (x, y) = (uv.x as f64 * w as f64 - 0.5, (1.0 - uv.y as f64) * h as f64 - 0.5);
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let p = |xx: i64, yy: i64| atlas.get_pixel(xx.clamp(0, w - 1) as u32, yy.clamp(0, h - 1) as u32).0;
    let mut out = [0u8; 4];
    for (c, o) in out.iter_mut().enumerate() {
        let v = p(x0, y0)[c] as f64 * (1.0 - fx) * (1.0 - fy) + p(x0 + 1, y0)[c] as f64 * fx * (1.0 - fy) + p(x0, y0 + 1)[c] as f64 * (1.0 - fx) * fy + p(x0 + 1, y0 + 1)[c] as f64 * fx * fy;
        *o = v.round().clamp(0.0, 255.0) as u8;
    }
    out
}

fn transformed(tris: &[Tri], m: glam::Mat4) -> Vec<Tri> {
    let nm = glam::Mat3::from_mat4(m).inverse().transpose();
    tris.iter().map(|t| t.map(|c| Vert { p: m.transform_point3(c.p), n: (nm * c.n).normalize_or_zero(), ..c })).collect()
}

/// three.js -> Unity.
fn unity(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, -v.z)
}

fn unity_rot(q: Quat) -> [f32; 4] {
    [-q.x, -q.y, q.z, q.w]
}

/// three.js Euler (XYZ order, radians).
fn euler(x: f32, y: f32, z: f32) -> Quat {
    Quat::from_euler(EulerRot::XYZ, x, y, z)
}

#[derive(Default)]
struct Builder {
    vertices: Vec<u8>,
    indices: Vec<u8>,
    vtotal: u32,
    itotal: u32,
    meshes: Vec<Mesh>,
    nodes: Vec<Node>,
}

impl Builder {
    /// Primitives of three.js triangles and a material index, as deduplicated vertices in Unity space.
    fn mesh(&mut self, name: &str, prims: Vec<(Vec<Tri>, u32)>) -> u32 {
        let mut out = Vec::new();
        for (tris, material) in prims {
            if tris.is_empty() {
                continue;
            }
            let mut index: HashMap<([u32; 10], [u8; 4]), u32> = HashMap::new();
            let mut verts: Vec<Vert> = Vec::new();
            let mut idx: Vec<u32> = Vec::new();
            for t in &tris {
                // reversed winding
                for c in [t[0], t[2], t[1]] {
                    let c = Vert { p: unity(c.p), n: unity(c.n), ..c };
                    let key = ([c.p.x, c.p.y, c.p.z, c.n.x, c.n.y, c.n.z, c.uv.x, c.uv.y, c.uv1.x, c.uv1.y].map(f32::to_bits), c.color);
                    let i = *index.entry(key).or_insert_with(|| {
                        verts.push(c);
                        verts.len() as u32 - 1
                    });
                    idx.push(i);
                }
            }
            assert!(verts.len() <= 65536, "{name}: {} vertices", verts.len());
            let (mut bmin, mut bmax) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for v in &verts {
                bmin = bmin.min(v.p);
                bmax = bmax.max(v.p);
                for f in v.p.to_array().iter().chain(&v.n.to_array()).chain(&[1.0f32, 0.0, 0.0, 1.0]) {
                    self.vertices.extend_from_slice(&f.to_le_bytes());
                }
                self.vertices.extend_from_slice(&v.color);
                for f in v.uv.to_array().iter().chain(&v.uv1.to_array()).chain(&[0.0f32, 0.0]) {
                    self.vertices.extend_from_slice(&f.to_le_bytes());
                }
            }
            for i in &idx {
                self.indices.extend_from_slice(&(*i as u16).to_le_bytes());
            }
            out.push(Primitive {
                base_vertex: self.vtotal,
                vertex_count: verts.len() as u32,
                first_index: self.itotal,
                index_count: idx.len() as u32,
                material: Some(material),
                bounds_min: bmin.to_array(),
                bounds_max: bmax.to_array(),
            });
            self.vtotal += verts.len() as u32;
            self.itotal += idx.len() as u32;
        }
        self.meshes.push(Mesh { name: name.to_string(), primitives: out });
        self.meshes.len() as u32 - 1
    }

    /// From a three.js local transform.
    fn node(&mut self, name: &str, parent: Option<u32>, t: Vec3, r: Quat, s: Vec3, mesh: Option<u32>, extras: Value) -> u32 {
        let i = self.nodes.len() as u32;
        self.nodes.push(Node { name: name.to_string(), parent, children: Vec::new(), translation: unity(t).to_array(), rotation: unity_rot(r), scale: s.to_array(), mesh, extras });
        if let Some(p) = parent {
            self.nodes[p as usize].children.push(i);
        }
        i
    }
}

/// InstancedMaterialLightWithId writing the light's color to `_Color` of the subtree's renderers.
fn light(id: i32) -> Value {
    json!({"lightId": id, "class": "InstancedMaterialLightWithId", "colorProperty": "_Color", "intensity": 1.0, "minAlpha": 0.0, "multiplyColorByAlpha": 0, "setColorOnly": false})
}

/// The environment part group the JS stage.html binds the subtree's visibility to.
fn with_part(mut extras: Value, name: &str) -> Value {
    extras["part"] = json!(name);
    extras
}

/// Alpha-weighted, so the transparent texels' color does not bleed into the glows' edges.
fn weighted_mean(pixels: impl Iterator<Item = [u8; 4]>) -> image::Rgba<u8> {
    let (mut rgb, mut a, mut plain, mut n) = ([0f64; 3], 0f64, [0f64; 3], 0f64);
    for p in pixels {
        let pa = p[3] as f64;
        for c in 0..3 {
            rgb[c] += p[c] as f64 * pa;
            plain[c] += p[c] as f64;
        }
        a += pa;
        n += 1.0;
    }
    let c = |i: usize| (if a > 0.0 { rgb[i] / a } else { plain[i] / n }).round().clamp(0.0, 255.0) as u8;
    image::Rgba([c(0), c(1), c(2), (a / n).round() as u8])
}

fn downscale(img: &image::RgbaImage, k: u32) -> image::RgbaImage {
    let (w, h) = (img.width() / k, img.height() / k);
    image::RgbaImage::from_fn(w, h, |x, y| weighted_mean((0..k).flat_map(|dy| (0..k).map(move |dx| img.get_pixel(x * k + dx, y * k + dy).0))))
}

/// The next mip (a 1-wide axis keeps its texel).
fn halve(img: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (img.width(), img.height());
    image::RgbaImage::from_fn((w / 2).max(1), (h / 2).max(1), |x, y| {
        weighted_mean([(2 * x, 2 * y), (2 * x + 1, 2 * y), (2 * x, 2 * y + 1), (2 * x + 1, 2 * y + 1)].into_iter().map(|(sx, sy)| img.get_pixel(sx.min(w - 1), sy.min(h - 1)).0))
    })
}

/// The full mip chain in Unity row order (bottom first) from a top-first image.
fn levels(top_first: &image::RgbaImage, texels: &mut Vec<u8>) -> Vec<TextureLevel> {
    let mut img = image::imageops::flip_vertical(top_first);
    let mut out = Vec::new();
    loop {
        while texels.len() % 16 != 0 {
            texels.push(0);
        }
        out.push(TextureLevel { offset: texels.len() as u64, size: img.as_raw().len() as u64, width: img.width(), height: img.height() });
        texels.extend_from_slice(img.as_raw());
        if img.width() == 1 && img.height() == 1 {
            break;
        }
        img = halve(&img);
    }
    out
}

fn texture(file: &str, levels: Vec<TextureLevel>) -> Texture {
    Texture {
        file: file.to_string(),
        format: TexelFormat::Rgba8Unorm,
        levels,
        game_data: false,
        // the JS stage shaders work in gamma space
        srgb: false,
        // three.js: LinearMipmapLinear for power-of-two images, ClampToEdge
        filter: 2,
        aniso: 1,
        mip_bias: 0.0,
        wrap_u: 1,
        wrap_v: 1,
        source_format: Some("PNG/JPEG (BeatSaber-Web-Replays)".into()),
        faces: 1,
    }
}

/// A Classic/Stage material; a light's color replaces the fixed (gamma) `_Color`.
fn material(name: &str, mode: u32, queue: i32, color: [f32; 4], tex: u32) -> Material {
    Material {
        name: name.to_string(),
        entry: Some(json!({"shader": "Classic/Stage", "renderQueue": queue, "keywords": [], "params": {"_Mode": mode, "_Color": color}})),
        main_texture: Some(tex),
        textures: BTreeMap::new(),
        base_color: [1.0; 4],
        double_sided: false,
    }
}

/// As gamma floats.
fn hex(s: &str, a: f32) -> [f32; 4] {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap();
    [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, a]
}

// Classic/Stage modes (shaders/classic.wgsl)
const MODE_STAGE: u32 = 0;
const MODE_BACKGLOW: u32 = 1;
const MODE_NEON: u32 = 2;
const MODE_CORE: u32 = 3;
const MODE_FLOOR: u32 = 4;
const MODE_COLUMNS: u32 = 5;
const MODE_TWISTER: u32 = 6;

/// The JS stage-colors.js targets (event type t -> id t + 1, as the game's v2 environments).
const ID_BACK: i32 = 1;
const ID_TUNNEL: i32 = 2;
const ID_LEFT_LASERS: i32 = 3;
const ID_RIGHT_LASERS: i32 = 4;
const ID_FLOOR: i32 = 5;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let assets = PathBuf::from(arg("--assets").unwrap_or_else(|| "crates/bsr-classic/assets".into()));
    let out = PathBuf::from(arg("--out").unwrap_or_else(|| "web/assets/classic.bsenv.gz".into()));
    let t0 = std::time::Instant::now();
    let bytes = build(&assets);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(9));
    gz.write_all(&bytes).expect("gzip");
    let packed = gz.finish().expect("gzip");
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).expect("out dir");
    }
    std::fs::write(&out, &packed).expect("write pack");
    println!("classic: {} bytes ({} raw) in {:.2} s -> {}", packed.len(), bytes.len(), t0.elapsed().as_secs_f64(), out.display());
}

fn build(assets: &Path) -> Vec<u8> {
    let mut b = Builder::default();
    let mut texels = Vec::new();

    // the atlas' right half (the left is the invisible sky) and the floor reflection, at a quarter of their size
    let atlas = image::open(assets.join("atlas.png")).expect("atlas.png").to_rgba8();
    assert_eq!((atlas.width(), atlas.height()), (4096, 2048), "atlas size");
    let right = image::imageops::crop_imm(&atlas, 2048, 0, 2048, 2048).to_image();
    let atlas_levels = levels(&downscale(&right, 4), &mut texels);
    let floorenv = image::open(assets.join("floorenv.jpg")).expect("floorenv.jpg").to_rgba8();
    let floor_levels = levels(&downscale(&floorenv, 4), &mut texels);
    let textures = vec![texture("atlas.png", atlas_levels), texture("floorenv.jpg", floor_levels)];
    const ATLAS: u32 = 0;
    const FLOORENV: u32 = 1;

    // queues: the JS render-order "background, additive, middle"
    let white = [1.0; 4];
    let materials = vec![
        material("ClassicStage", MODE_STAGE, 2000, white, ATLAS),
        material("ClassicBackglow", MODE_BACKGLOW, 2501, white, ATLAS),
        material("ClassicNeon", MODE_NEON, 2502, white, ATLAS),
        material("ClassicLaserCore", MODE_CORE, 2502, white, ATLAS),
        // materials.js TEXT_NORMAL, as a constant
        material("ClassicTextGlow", MODE_NEON, 2502, hex("#444444", 1.0), ATLAS),
        material("ClassicFloor", MODE_FLOOR, 2000, white, FLOORENV),
        material("ClassicColumns", MODE_COLUMNS, 2000, white, ATLAS),
        material("ClassicTwister", MODE_TWISTER, 2000, white, ATLAS),
    ];
    let (m_stage, m_backglow, m_neon, m_core, m_textglow, m_floor, m_columns, m_twister) = (0, 1, 2, 3, 4, 5, 6, 7);

    let normal = read_obj(&assets.join("stagenormal.obj"));
    let additive = read_obj(&assets.join("stageadditive.obj"));
    let part = |tris: &[Tri], f: &dyn Fn(Vec2) -> bool| -> Vec<Tri> { tris.iter().filter(|t| f(centroid(t))).copied().collect() };
    let mut plain = part(&normal, &|c| normal_region(c) == NormalRegion::Plain);
    let mut backglow = part(&normal, &|c| normal_region(c) == NormalRegion::Backglow);
    let skipped_sky = normal.iter().filter(|t| normal_region(centroid(t)) == NormalRegion::Sky).count();
    let mut tunnel = part(&additive, &|c| additive_region(c) == AdditiveRegion::Tunnel);
    let mut floor_neon = part(&additive, &|c| additive_region(c) == AdditiveRegion::Floor);
    let mut text_glow = part(&additive, &|c| additive_region(c) == AdditiveRegion::TextGlow);
    let other = additive.iter().filter(|t| matches!(additive_region(centroid(t)), AdditiveRegion::Plain | AdditiveRegion::LeftLaser | AdditiveRegion::RightLaser)).count();
    assert_eq!(other, 0, "stageadditive.obj: triangles outside the light masks");
    for t in [&mut plain, &mut backglow, &mut tunnel, &mut floor_neon, &mut text_glow] {
        atlas_uv(t);
    }
    println!("stagenormal: {} structure + {} back-glow triangles ({skipped_sky} sky left out); stageadditive: tunnel {}, floor {}, text glow {}", plain.len(), backglow.len(), tunnel.len(), floor_neon.len(), text_glow.len());

    // the laser core keeps its white texel, the glow quad takes the light's color (the JS leftlaser.obj samples the
    // right-laser mask too, so both sides took the right lasers' color; here each side its own)
    let laser = |file: &str| -> (Vec<Tri>, Vec<Tri>) {
        let tris = read_obj(&assets.join(file));
        let (mut core, mut glow): (Vec<Tri>, Vec<Tri>) = tris.iter().partition(|t| additive_region(centroid(t)) == AdditiveRegion::Plain);
        atlas_uv(&mut core);
        atlas_uv(&mut glow);
        (core, glow)
    };

    // twister.js: each ring a 4-segment lathe of a square profile, its UVs pinned to a dark atlas texel (sampled at full
    // size: the quarter-size copy would blend in the white texel beside it); turned into the XY plane by the entity's
    // rotation (90, 0, 0), each ring its own node so the twist turns it about its axis
    let ring_texel = atlas_texel(&atlas, Vec2::new(0.77, 0.001));
    let twister_ring = |radius: f32| {
        let th = 0.37f32;
        let profile = [Vec2::new(radius - th, th), Vec2::new(radius - th, -th), Vec2::new(radius + th, -th), Vec2::new(radius + th, th), Vec2::new(radius - th, th)];
        let segments = 4;
        let grid: Vec<Vec<Vec3>> = (0..=segments)
            .map(|i| {
                let phi = i as f32 / segments as f32 * std::f32::consts::TAU;
                profile.iter().map(|p| Vec3::new(phi.sin() * p.x, p.y, phi.cos() * p.x)).collect()
            })
            .collect();
        let uv = Vec2::new((0.77 - 0.5) * 2.0, 0.001);
        let v = |p: Vec3| Vert { p, n: Vec3::Y, uv, uv1: Vec2::ZERO, color: ring_texel };
        let mut tris = Vec::new();
        for i in 0..segments {
            for j in 0..profile.len() - 1 {
                let (a, bb, c, d) = (grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]);
                // LatheGeometry's faces (a, b, d), (b, c, d)
                tris.push([v(a), v(bb), v(d)]);
                tris.push([v(bb), v(c), v(d)]);
            }
        }
        transformed(&tris, glam::Mat4::from_quat(euler(std::f32::consts::FRAC_PI_2, 0.0, 0.0)))
    };

    // audio-columns.js: one box per side and bin (32), 0.55 apart in z; the vertex stage scales the heights by the bins
    // (uv1 = (bin, side of the box's middle))
    let columns = {
        let boxv = read_obj(&assets.join("audiocolumn.obj"));
        let mut tris = Vec::new();
        let mut z = 0.0f32;
        for bin in 0..32 {
            for side in [1.0f32, -1.0] {
                // tick(): the first-made boxes take the highest bins
                let level_bin = 31 - bin;
                for t in &boxv {
                    tris.push(t.map(|c| Vert {
                        p: Vec3::new(c.p.x + side * 18.0, c.p.y.signum(), c.p.z + z),
                        uv: Vec2::new((c.uv.x - 0.5) * 2.0, c.uv.y),
                        uv1: Vec2::new(level_bin as f32, c.p.y.signum()),
                        color: atlas_texel(&atlas, c.uv),
                        ..c
                    }));
                }
                z -= 0.55;
            }
        }
        tris
    };

    // stage.html: a 3 x 2 plane, rotation (-90, 0, 0)
    let floor = {
        let c = |x: f32, y: f32| Vert { p: Vec3::new(x * 1.5, 0.0, -y), n: Vec3::Y, uv: Vec2::new((x + 1.0) * 0.5, (y + 1.0) * 0.5), uv1: Vec2::ZERO, color: [255; 4] };
        let (a, bb, cc, d) = (c(-1.0, 1.0), c(1.0, 1.0), c(-1.0, -1.0), c(1.0, -1.0));
        vec![[a, cc, bb], [cc, d, bb]]
    };

    // stage.html's transforms
    let root = b.node("ClassicEnvironment", None, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, None, json!({}));
    let stage = b.node("Stage", Some(root), Vec3::new(0.0, -1.0, 0.0), Quat::IDENTITY, Vec3::ONE, None, json!({}));
    let mesh = b.mesh("stagenormal", vec![(plain, m_stage), (backglow, m_backglow)]);
    b.node("StageNormal", Some(stage), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Some(mesh), with_part(light(ID_BACK), "platform"));
    let mesh = b.mesh("tunnelneon", vec![(tunnel, m_neon)]);
    b.node("TunnelNeon", Some(stage), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Some(mesh), with_part(light(ID_TUNNEL), "platform"));
    let mesh = b.mesh("floorneon", vec![(floor_neon, m_neon)]);
    b.node("FloorNeon", Some(stage), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Some(mesh), with_part(light(ID_FLOOR), "platform"));
    let mesh = b.mesh("textglow", vec![(text_glow, m_textglow)]);
    b.node("TextGlow", Some(stage), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Some(mesh), with_part(json!({}),"platform"));

    // stage-lasers.js rests at rotation (0, 35° · dir, 50° · dir); the spin about Y is a LightRotationEventEffect on a
    // base node holding the tilted laser (three.js Euler XYZ applies Y after Z)
    let (left_core, left_glow) = laser("leftlaser.obj");
    let (right_core, right_glow) = laser("rightlaser.obj");
    let left_mesh = b.mesh("leftlaser", vec![(left_core, m_core), (left_glow, m_neon)]);
    let right_mesh = b.mesh("rightlaser", vec![(right_core, m_core), (right_glow, m_neon)]);
    for (side, dir, event, id, mesh) in [("Left", -1.0f32, 12, ID_LEFT_LASERS, left_mesh), ("Right", 1.0, 13, ID_RIGHT_LASERS, right_mesh)] {
        let group = b.node(&format!("{side}Lasers"), Some(stage), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, None, with_part(json!({}),"lasers"));
        for k in 0..5 {
            let rot_id = if dir < 0.0 { k } else { 5 + k };
            let base = b.node(
                &format!("{side}Laser{k}"),
                Some(group),
                Vec3::new(5.0 * dir, 2.0, -40.0 - 4.0 * k as f32),
                euler(0.0, 35f32.to_radians() * dir, 0.0),
                Vec3::ONE,
                None,
                // speedMult 2.25: 20 deg/s per value in the game's effect, 45 in the JS stage
                json!({"laserRot": [{"rotId": rot_id, "eventType": event, "axis": [0.0, 1.0, 0.0], "speedMult": 2.25, "startAngle": 0.0, "randomSign": 1, "randomRange": 180.0}]}),
            );
            b.node("Laser", Some(base), Vec3::ZERO, euler(0.0, 0.0, 50f32.to_radians() * dir), Vec3::new(1.0, 5.0, 1.0), Some(mesh), light(id));
        }
    }

    // not under the substage; each ring takes the back glow's light (for its fog)
    let twister = b.node("Twister", Some(root), Vec3::new(0.0, 0.0, -35.0), Quat::IDENTITY, Vec3::ONE, None, with_part(json!({}),"twister"));
    for s in 0..12 {
        let mesh = b.mesh(&format!("twister{s}"), vec![(twister_ring(6.0 + 0.4 * s as f32), m_twister)]);
        let mut extras = light(ID_BACK);
        extras["classicTwisterRing"] = json!(s);
        b.node(&format!("Ring{s}"), Some(twister), Vec3::new(0.0, 0.0, 1.4 * s as f32), Quat::IDENTITY, Vec3::ONE, Some(mesh), extras);
    }

    // stageNormal's look (its fog toward the back glow color)
    let mesh = b.mesh("audiocolumns", vec![(columns, m_columns)]);
    b.node("AudioColumns", Some(root), Vec3::new(0.0, -19.0, 5.0), Quat::IDENTITY, Vec3::ONE, Some(mesh), with_part(light(ID_BACK), "audioColumns"));

    let mesh = b.mesh("floor", vec![(floor, m_floor)]);
    b.node("Floor", Some(root), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, Some(mesh), with_part(json!({}),"floor"));

    while b.indices.len() % 4 != 0 {
        b.indices.push(0);
    }
    assert_eq!(b.vertices.len(), b.vtotal as usize * VERTEX_STRIDE);

    // the light show's data, lighting.json in the exporter's form
    let red = hex("#f01978", 1.0); // the JS DEFAULT_COLORS.redEventColor
    let blue = hex("#2064a8", 1.0); // DEFAULT_COLORS.blueEventColor
    let zero = [0.0f32; 4];
    // The `classic` block replaces the game's LightSwitchEventEffect with the JS stage-colors.js transitions. The JS
    // back glow has its own color pair: the scheme's color times a multiplier (exact on the JS palette, the same shift
    // on other colors). The bright colors: classic_bright (0.6 x the saturation) times a correction giving the JS
    // bright variants exactly. Lasers turn off at once.
    let color_ref = |source: &str, m: [f32; 3]| json!({"source": source, "multiplier": [m[0], m[1], m[2], 1.0]});
    // [blue, red]: #2851b8 / #2064a8 and #ff1f81 / #f01978
    const BACK_MULT: [[f32; 3]; 2] = [[1.25, 0.81, 1.0952381], [1.0625, 1.24, 1.075]];
    // the JS bright variant / classic_bright of the normal color
    const EVENT_BRIGHT: [[f32; 3]; 2] = [[1.0294118, 1.0048095, 1.0], [1.0, 0.9496555, 1.0140056]];
    const BACK_BRIGHT: [[f32; 3]; 2] = [[0.6505947, 1.1042008, 0.9294118], [1.0, 0.8872305, 0.9810479]];
    let switches: Vec<Value> = (0..5)
        .map(|t| {
            // BG_OFF, NEON_OFF
            let off = if t == 0 { hex("#081a0f", 1.0) } else { hex("#000000", 1.0) };
            let laser = t == 2 || t == 3;
            let (m, bright) = if t == 0 { (BACK_MULT, BACK_BRIGHT) } else { ([[1.0; 3]; 2], EVENT_BRIGHT) };
            let bright: Vec<[f32; 4]> = bright.iter().map(|b| [b[0], b[1], b[2], 1.0]).collect();
            json!({
                "eventType": t, "lightsId": t + 1, "offColorIntensity": 0.0, "lightOnStart": true,
                "classic": {"offColor": off, "brightSaturation": 0.6, "brightMultiplier": bright, "onDuration": 0.005, "fadeDuration": 0.5, "offDuration": if laser { 0.005 } else { 0.5 }, "startValue": if t == 1 || t == 4 { 5 } else { 1 }},
                "colors": {
                    "lightColor0": color_ref("EnvironmentColor0", m[0]), "lightColor1": color_ref("EnvironmentColor1", m[1]),
                    "highlightColor0": color_ref("EnvironmentColor0", m[0]), "highlightColor1": color_ref("EnvironmentColor1", m[1]),
                    "lightColor0Boost": color_ref("EnvironmentColor0Boost", m[0]), "lightColor1Boost": color_ref("EnvironmentColor1Boost", m[1]),
                    "highlightColor0Boost": color_ref("EnvironmentColor0Boost", m[0]), "highlightColor1Boost": color_ref("EnvironmentColor1Boost", m[1]),
                }
            })
        })
        .collect();
    let lighting = json!({
        "objectStyle": "classic",
        "colorScheme": {
            "source": "classic (BeatSaber-Web-Replays origin/master defaults)", "supportsBoost": false,
            "color0": red, "color1": blue, "colorW": [0.7254902, 0.7254902, 0.7254902, 1.0],
            "color0Boost": zero, "color1Boost": zero, "colorWBoost": zero,
            // COLORS.BEAT_RED / BEAT_BLUE, DEFAULT_COLORS.wallColor
            "saberA": hex("#bf2121", 1.0), "saberB": hex("#2064a8", 1.0), "obstacle": hex("#f01978", 1.0)
        },
        "environmentColorAssets": {"EnvironmentColor1": "color0", "EnvironmentColor0": "color1", "EnvironmentColor1Boost": "color0Boost", "EnvironmentColor0Boost": "color1Boost"},
        "environmentSizeData": {"floorType": 0, "ceilingType": 0, "trackLaneType": 1},
        "switches": switches,
        // twister.js on the ring events 8 / 9
        "classicTwister": {},
        // the JS stage has no fog
        "fog": {"attenuation": 0.0, "offset": 0.0, "heightFogStartY": -300.0, "heightFogHeight": 10.0, "autoExposureLimit": 1000.0, "legacyAutoExposure": false, "noteSpawnIntensity": 1.0}
    });

    let meta = Meta { env: "classic".into(), scene: Some("ClassicEnvironment".into()), source: "bsr-classic: BeatSaber-Web-Replays origin/master stage".into(), vertex_count: b.vtotal, index_count: b.itotal };
    println!("{} nodes, {} meshes, {} vertices, {} indices, texels {} bytes", b.nodes.len(), b.meshes.len(), b.vtotal, b.itotal, texels.len());
    let mut w = Writer::default();
    w.json(tag::META, &meta);
    w.json(tag::NODES, &b.nodes);
    w.json(tag::MESHES, &b.meshes);
    w.json(tag::MATERIALS, &materials);
    w.json(tag::TEXTURES, &textures);
    w.json(tag::ENV_DATA, &json!({"lighting": lighting}));
    w.raw(tag::VERTICES, b.vertices);
    w.raw(tag::INDICES, b.indices);
    w.raw(tag::TEXELS, texels);
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_game::{LightFrame, LightOptions, LightShow, NodeRef, ReplayTrack};

    fn pack_bytes() -> Vec<u8> {
        build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"))
    }

    #[test]
    fn pack_is_reproducible_and_complete() {
        let bytes = pack_bytes();
        assert!(bytes == pack_bytes(), "the build is deterministic");
        let p = bsr_pack::Pack::read(&bytes).expect("pack");
        assert!(p.materials.iter().all(|m| m.entry.as_ref().unwrap()["shader"] == "Classic/Stage" && m.main_texture.is_some()));
        let parts = |id: i64| p.nodes.iter().filter(|n| n.extras["lightId"].as_i64() == Some(id)).count();
        // id 1: the stage, the 12 twister rings, the columns; 2 / 5: the tunnel / floor neons; 3 / 4: five lasers a side
        assert_eq!([parts(1), parts(2), parts(3), parts(4), parts(5)], [14, 1, 5, 5, 1]);
        assert_eq!(p.nodes.iter().filter(|n| n.extras["classicTwisterRing"].is_u64()).count(), 12);
        assert_eq!(p.nodes.iter().filter(|n| n.extras["laserRot"].is_array()).count(), 10);
        let tagged = |name: &str| p.nodes.iter().filter(|n| n.extras["part"] == name).map(|n| n.name.as_str()).collect::<Vec<_>>();
        assert_eq!(tagged("platform"), ["StageNormal", "TunnelNeon", "FloorNeon", "TextGlow"]);
        assert_eq!(tagged("lasers"), ["LeftLasers", "RightLasers"]);
        assert_eq!((tagged("twister"), tagged("audioColumns"), tagged("floor")), (vec!["Twister"], vec!["AudioColumns"], vec!["Floor"]));
        // texture levels in table order (the streaming upload relies on it), full mip chains
        let mut end = 0;
        for t in &p.textures {
            for l in &t.levels {
                assert!(l.offset >= end && l.size == t.format.level_size(l.width, l.height));
                end = l.offset + l.size;
            }
            assert_eq!(t.levels.last().map(|l| (l.width, l.height)), Some((1, 1)));
        }
        assert_eq!(p.env_data["lighting"]["objectStyle"], "classic");
        for m in &p.meshes {
            for pr in &m.primitives {
                assert!(pr.index_count % 3 == 0 && pr.index_count > 0 && pr.base_vertex + pr.vertex_count <= p.meta.vertex_count, "{}", m.name);
            }
        }
    }

    /// The light show on the pack with a catalog map's events around 62 s (skipped without the catalog).
    #[test]
    fn light_show_drives_the_stage() {
        const MAP: &str = r"D:\bsq-perf\pcref\webparity\maps\9B17D921D39958718C48CC1CDC0114794882EE12.zip";
        const REPLAY: &str = r"D:\bsq-perf\pcref\webparity\replays\34862894.bsor";
        let (Ok(zip), Ok(bsor)) = (std::fs::read(MAP), std::fs::read(REPLAY)) else {
            eprintln!("catalog map not found: skipped");
            return;
        };
        let files = bsr_format::package::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).unwrap());
        let replay = bsr_format::bsor::decode(&bsor).unwrap();
        let map = files.load(&replay.info.mode, &replay.info.difficulty).unwrap().unwrap();
        let track = ReplayTrack::new(&replay);
        let bytes = pack_bytes();
        let pack = bsr_pack::Pack::read(&bytes).unwrap();
        let mut show = LightShow::new(&map, &pack, &track.times, &LightOptions { time_scale: track.time_scale, ..LightOptions::default() });
        let rig = show.rig().clone();
        let mut f = LightFrame::default();
        let mut at = |t: f64| {
            show.frame(t, &mut f);
            f.clone()
        };
        let (red, bg_off, black) = (hex("#f01978", 1.0), hex("#081a0f", 1.0), [0.0, 0.0, 0.0, 1.0]);
        let close = |a: [f32; 4], b: [f32; 4], tol: f32| a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= tol);
        // 61.736 type 2 value 0: the left lasers off at once; 61.240 type 0 value 0: the back glow fades to BG_OFF over
        // 500 ms (61.73: nearly there)
        assert_eq!(at(61.9).id_colors[3], black);
        assert!(close(at(61.735).id_colors[1], bg_off, 0.03), "{:?}", at(61.735).id_colors[1]);
        // 62.479 types 0 / 1 / 4 value 5: red on in 5 ms (the back glow its own BG_RED)
        let on = at(62.6);
        assert!(close(on.id_colors[1], hex("#ff1f81", 1.0), 1e-4) && close(on.id_colors[5], red, 1e-4), "{:?}", &on.id_colors[1..6]);
        // 62.727 type 4 value 7: from the bright red to red over 500 ms; 73 ms in: g 0.439 -> 0.389
        let g = at(62.8).id_colors[5][1];
        assert!((g - 0.389).abs() < 0.02, "{g}");
        let lasers: Vec<usize> = rig.units.iter().enumerate().filter(|(_, u)| u.light_id == 3).map(|(i, _)| i).collect();
        assert_eq!(lasers.len(), 5);
        let fr = at(62.02);
        assert!(lasers.iter().all(|&u| fr.units[u].color == fr.id_colors[3]));
        // 61.988 event 12 value 7: the left lasers spin (45 deg/s per value)
        let base = pack.nodes.iter().position(|n| n.name == "LeftLaser0").unwrap() as u32;
        let ti = rig.transforms.iter().position(|r| *r == NodeRef::scene(base)).expect("the laser's spin drives its base");
        let (r0, r1) = (at(62.1).transforms[ti].rotation, at(62.3).transforms[ti].rotation);
        let turned = r0.angle_between(r1).to_degrees();
        assert!((turned - 0.2 * 7.0 * 45.0).abs() < 2.0, "{turned}");
        // the twister: ring k at 3 · 1.05^k times the twist, which the ring events move (62.810 event 8)
        let ring = |k: usize| {
            let n = pack.nodes.iter().position(|n| n.name == format!("Ring{k}")).unwrap() as u32;
            rig.transforms.iter().position(|r| *r == NodeRef::scene(n)).expect("the ring's twist")
        };
        let fr = at(63.6);
        let (a0, a11) = (fr.transforms[ring(0)].rotation.to_axis_angle(), fr.transforms[ring(11)].rotation.to_axis_angle());
        assert!(a0.1 > 1e-3 && (a0.0.z.abs() - 1.0).abs() < 1e-4, "{a0:?}");
        assert!((a11.1 / a0.1 - 1.05f32.powi(11)).abs() < 1e-3, "{a0:?} {a11:?}");
        assert!(at(62.8).transforms[ring(0)].rotation.angle_between(fr.transforms[ring(0)].rotation) > 1e-3);
    }
}
