use super::{MeshData, SubMesh};
use crate::{AssetBundle, Error, ObjRef, Value};

/// Tiled repeats from the bottom-left, the last tile cut (measured in game).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpriteDrawMode {
    Simple,
    Sliced,
    Tiled,
    /// Tiled with SpriteTileMode Adaptive: m_AdaptiveModeThreshold's bits.
    Adaptive(u32),
}

impl SpriteDrawMode {
    pub fn from_serialized(mode: i64, tile_mode: i64, threshold: f32) -> Option<SpriteDrawMode> {
        match mode {
            0 => Some(SpriteDrawMode::Simple),
            1 => Some(SpriteDrawMode::Sliced),
            2 if tile_mode == 1 => Some(SpriteDrawMode::Adaptive(threshold.to_bits())),
            2 => Some(SpriteDrawMode::Tiled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SpriteData {
    pub name: String,
    pub texture: Option<ObjRef>,
    pub texture_size: [f32; 2],
    pub rect: [f32; 4],
    pub texture_rect: [f32; 4],
    pub texture_rect_offset: [f32; 2],
    /// left, bottom, right, top
    pub border: [f32; 4],
    pub pixels_per_unit: f32,
    pub pivot: [f32; 2],
    /// (ppu, pivot x, ppu, pivot y) in texels
    pub uv_transform: [f32; 4],
    /// m_RD's TexCoord0 is zero-filled
    pub mesh: MeshData,
}

fn rect(v: Option<&Value>) -> [f32; 4] {
    v.map_or([0.0; 4], |r| {
        [
            r.float("x"),
            r.float("y"),
            r.float("width"),
            r.float("height"),
        ]
    })
}

fn xy(v: Option<&Value>) -> [f32; 2] {
    v.map_or([0.0; 2], |p| [p.float("x"), p.float("y")])
}

impl SpriteData {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<SpriteData, Error> {
        let s = ab.read(r)?;
        let name = s.string("m_Name").to_string();
        let rd = s
            .get("m_RD")
            .ok_or_else(|| Error::Format(format!("sprite {name:?} without m_RD")))?;
        let texture = rd.get("texture").and_then(|p| ab.resolve(r.0, p));
        if texture.is_none()
            && s.get("m_SpriteAtlas")
                .is_some_and(|a| a.int("m_PathID") != 0)
        {
            return Err(Error::Format(format!(
                "sprite {name:?}: packed in a SpriteAtlas (not read)"
            )));
        }
        let texture_size = match texture {
            Some(t) => {
                let tv = ab.read(t)?;
                [tv.float("m_Width"), tv.float("m_Height")]
            }
            None => [0.0; 2],
        };
        let border = s.get("m_Border").map_or([0.0; 4], |b| b.vec4());
        Ok(SpriteData {
            name,
            texture,
            texture_size,
            rect: rect(s.get("m_Rect")),
            texture_rect: rect(rd.get("textureRect")),
            texture_rect_offset: xy(rd.get("textureRectOffset")),
            border,
            pixels_per_unit: s.float("m_PixelsToUnits"),
            pivot: xy(s.get("m_Pivot")),
            uv_transform: rd.get("uvTransform").map_or([0.0; 4], |u| u.vec4()),
            mesh: MeshData::from_value(ab, rd)?,
        })
    }

    pub fn mesh_uv(&self, p: [f32; 3]) -> [f32; 2] {
        let [px, ox, py, oy] = self.uv_transform;
        [
            (p[0] * px + ox) / self.texture_size[0],
            (p[1] * py + oy) / self.texture_size[1],
        ]
    }

    /// Sprites.DataUtility.GetOuterUV: the packed texture rect (inferred).
    pub fn outer_uv(&self) -> [f32; 4] {
        let [w, h] = self.texture_size;
        let [x, y, tw, th] = self.texture_rect;
        [x / w, y / h, (x + tw) / w, (y + th) / h]
    }

    /// Sprites.DataUtility.GetPadding: left, bottom, right, top of the rect the packed texture
    /// rect leaves out (inferred).
    pub fn padding(&self) -> [f32; 4] {
        let [ox, oy] = self.texture_rect_offset;
        let [_, _, tw, th] = self.texture_rect;
        [ox, oy, self.rect[2] - tw - ox, self.rect[3] - th - oy]
    }

    pub fn slice_uvs(&self) -> ([f32; 4], [f32; 4]) {
        let [w, h] = self.texture_size;
        let ox = self.texture_rect[0] - self.texture_rect_offset[0];
        let oy = self.texture_rect[1] - self.texture_rect_offset[1];
        let [_, _, rw, rh] = self.rect;
        let [l, b, r, t] = self.border;
        (
            [ox / w, oy / h, (ox + rw) / w, (oy + rh) / h],
            [
                (ox + l) / w,
                (oy + b) / h,
                (ox + rw - r) / w,
                (oy + rh - t) / h,
            ],
        )
    }
}

const MAX_TILES: f32 = 4096.0;

struct QuadMesh {
    mesh: MeshData,
    color: [f32; 4],
}

impl QuadMesh {
    fn quad(&mut self, x: [f32; 2], y: [f32; 2], u: [f32; 2], v: [f32; 2]) {
        if x[0] == x[1] || y[0] == y[1] {
            return;
        }
        let m = &mut self.mesh;
        let base = m.positions.len() as u32;
        for (px, py, pu, pv) in [
            (x[0], y[0], u[0], v[0]),
            (x[0], y[1], u[0], v[1]),
            (x[1], y[1], u[1], v[1]),
            (x[1], y[0], u[1], v[0]),
        ] {
            m.positions.push([px, py, 0.0]);
            m.colors.push(self.color);
            m.uvs[0].push([pu, pv, 0.0, 0.0]);
        }
        m.indices
            .extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
    }
}

fn spans(
    origin: f32,
    size: f32,
    border: [f32; 2],
    uv: [f32; 4],
    tile: Option<f32>,
    stretch: Option<f32>,
) -> Vec<([f32; 2], [f32; 2])> {
    let (mut lo, mut hi) = (border[0], border[1]);
    if lo + hi > size && lo + hi > 0.0 {
        let k = size / (lo + hi);
        lo *= k;
        hi *= k;
    }
    let edges = [origin, origin + lo, origin + size - hi, origin + size];
    let len = edges[2] - edges[1];
    let mut out = vec![([edges[0], edges[1]], [uv[0], uv[1]])];
    match (tile, stretch) {
        // Adaptive: whole tiles, each stretched to at most (1 + threshold) x before one is added
        (Some(t), Some(s)) if t > 0.0 && len / t <= MAX_TILES => {
            let count = (len / (t * (1.0 + s.max(0.0)))).ceil() as usize;
            for k in 0..count {
                let a = edges[1] + len * k as f32 / count as f32;
                let b = edges[1] + len * (k + 1) as f32 / count as f32;
                out.push(([a, b], [uv[1], uv[2]]));
            }
        }
        (Some(t), None) if t > 0.0 && len / t <= MAX_TILES => {
            let count = (len / t).ceil() as usize;
            for k in 0..count {
                let a = edges[1] + k as f32 * t;
                let b = (a + t).min(edges[2]);
                let cut = (b - a) / t;
                out.push(([a, b], [uv[1], uv[1] + cut * (uv[2] - uv[1])]));
            }
        }
        _ => out.push(([edges[1], edges[2]], [uv[1], uv[2]])),
    }
    out.push(([edges[2], edges[3]], [uv[2], uv[3]]));
    out
}

impl SpriteData {
    /// Borders that do not fit shrink in proportion (as UGUI's GetAdjustedBorders; unverified).
    pub fn draw_mesh(&self, mode: SpriteDrawMode, size: [f32; 2], color: [f32; 4]) -> MeshData {
        let mut q = QuadMesh {
            mesh: MeshData {
                name: format!("sprite {}", self.name),
                uvs: vec![Vec::new(); 8],
                ..Default::default()
            },
            color,
        };
        if mode == SpriteDrawMode::Simple {
            let m = &mut q.mesh;
            m.positions = self.mesh.positions.clone();
            m.colors = vec![color; m.positions.len()];
            m.uvs[0] = self
                .mesh
                .positions
                .iter()
                .map(|&p| {
                    let [u, v] = self.mesh_uv(p);
                    [u, v, 0.0, 0.0]
                })
                .collect();
            for s in &self.mesh.submeshes {
                let from = s.first_index as usize;
                let to = (from + s.index_count as usize).min(self.mesh.indices.len());
                for &i in self.mesh.indices.get(from..to).unwrap_or(&[]) {
                    m.indices
                        .push((i as i64 + s.base_vertex as i64).max(0) as u32);
                }
            }
        } else {
            let ppu = self.pixels_per_unit;
            let [l, b, r, t] = self.border.map(|p| p / ppu);
            let (outer, inner) = self.slice_uvs();
            let tiled = matches!(mode, SpriteDrawMode::Tiled | SpriteDrawMode::Adaptive(_));
            let stretch = match mode {
                SpriteDrawMode::Adaptive(s) => Some(f32::from_bits(s)),
                _ => None,
            };
            let tile_w = tiled.then(|| (self.rect[2] - self.border[0] - self.border[2]) / ppu);
            let tile_h = tiled.then(|| (self.rect[3] - self.border[1] - self.border[3]) / ppu);
            let xs = spans(
                -self.pivot[0] * size[0],
                size[0],
                [l, r],
                [outer[0], inner[0], inner[2], outer[2]],
                tile_w,
                stretch,
            );
            let ys = spans(
                -self.pivot[1] * size[1],
                size[1],
                [b, t],
                [outer[1], inner[1], inner[3], outer[3]],
                tile_h,
                stretch,
            );
            for (y, v) in &ys {
                for (x, u) in &xs {
                    q.quad(*x, *y, *u, *v);
                }
            }
        }
        let m = &mut q.mesh;
        m.vertex_count = m.positions.len();
        m.submeshes.push(SubMesh {
            first_index: 0,
            index_count: m.indices.len() as u32,
            topology: 0,
            base_vertex: 0,
        });
        q.mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> SpriteData {
        SpriteData {
            name: "window".into(),
            texture: Some((0, 1)),
            texture_size: [128.0, 135.0],
            rect: [0.0, 0.0, 128.0, 135.0],
            texture_rect: [0.0, 0.0, 128.0, 135.0],
            texture_rect_offset: [0.0, 0.0],
            border: [62.0, 6.0, 62.0, 25.0],
            pixels_per_unit: 85.0,
            pivot: [0.5, 0.5],
            uv_transform: [85.0, 64.0, 85.0, 67.5],
            mesh: MeshData {
                positions: vec![
                    [-64.0 / 85.0, -67.5 / 85.0, 0.0],
                    [64.0 / 85.0, 67.5 / 85.0, 0.0],
                    [64.0 / 85.0, -67.5 / 85.0, 0.0],
                ],
                indices: vec![0, 1, 2],
                submeshes: vec![SubMesh {
                    first_index: 0,
                    index_count: 3,
                    topology: 0,
                    base_vertex: 0,
                }],
                ..Default::default()
            },
        }
    }

    fn rows(m: &MeshData) -> Vec<(f32, f32, f32, f32)> {
        let mut r: Vec<(f32, f32, f32, f32)> = m
            .positions
            .chunks(4)
            .zip(m.uvs[0].chunks(4))
            .filter(|(p, _)| p[0][0] < -0.7)
            .map(|(p, uv)| (p[0][1], p[1][1], uv[0][1], uv[1][1]))
            .collect();
        r.sort_by(|a, b| a.0.total_cmp(&b.0));
        r
    }

    #[test]
    fn simple_maps_positions_through_uv_transform() {
        let m = window().draw_mesh(SpriteDrawMode::Simple, [1.0; 2], [1.0, 0.5, 0.25, 1.0]);
        assert_eq!(m.indices, vec![0, 1, 2]);
        assert_eq!(m.uvs[0][0], [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(m.uvs[0][1], [1.0, 1.0, 0.0, 0.0]);
        assert_eq!(m.colors[2], [1.0, 0.5, 0.25, 1.0]);
    }

    #[test]
    fn sliced_keeps_corners_and_stretches_the_middle() {
        let m = window().draw_mesh(SpriteDrawMode::Sliced, [1.54, 2.73], [1.0; 4]);
        assert_eq!(m.positions.len(), 9 * 4);
        let r = rows(&m);
        let y0 = -1.365;
        assert!((r[0].0 - y0).abs() < 1e-6 && (r[0].1 - (y0 + 6.0 / 85.0)).abs() < 1e-6);
        assert!((r[2].1 - 1.365).abs() < 1e-6 && (r[2].0 - (1.365 - 25.0 / 85.0)).abs() < 1e-6);
        assert!((r[1].2 - 6.0 / 135.0).abs() < 1e-6 && (r[1].3 - 110.0 / 135.0).abs() < 1e-6);
    }

    #[test]
    fn tiled_starts_at_the_bottom_and_cuts_the_last_tile() {
        let m = window().draw_mesh(SpriteDrawMode::Tiled, [1.54, 2.73], [1.0; 4]);
        let r = rows(&m);
        let tile = 104.0 / 85.0;
        let first = -1.365 + 6.0 / 85.0;
        assert_eq!(r.len(), 4);
        assert!((r[1].0 - first).abs() < 1e-6 && (r[1].1 - (first + tile)).abs() < 1e-5);
        assert!((r[1].3 - 110.0 / 135.0).abs() < 1e-6);
        let cut = (1.365 - 25.0 / 85.0 - (first + tile)) / tile;
        assert!((r[2].3 - (6.0 + cut * 104.0) / 135.0).abs() < 1e-5);
        assert!((r[2].2 - 6.0 / 135.0).abs() < 1e-6);
    }

    #[test]
    fn adaptive_fits_whole_tiles() {
        let star = SpriteData {
            texture_size: [80.0, 80.0],
            rect: [0.0, 0.0, 80.0, 80.0],
            texture_rect: [0.0, 0.0, 80.0, 80.0],
            border: [0.0; 4],
            pixels_per_unit: 100.0,
            ..window()
        };
        let m = star.draw_mesh(
            SpriteDrawMode::Adaptive(0f32.to_bits()),
            [15.0, 15.0],
            [1.0; 4],
        );
        let mut xs: Vec<(f32, f32, f32, f32)> = m
            .positions
            .chunks(4)
            .zip(m.uvs[0].chunks(4))
            .filter(|(p, _)| p[0][1] == -7.5)
            .map(|(p, uv)| (p[0][0], p[2][0], uv[0][0], uv[2][0]))
            .collect();
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(xs.len(), 19);
        for (k, x) in xs.iter().enumerate() {
            assert!((x.0 - (-7.5 + k as f32 * 15.0 / 19.0)).abs() < 1e-5);
            assert!((x.1 - x.0 - 15.0 / 19.0).abs() < 1e-5);
            assert_eq!((x.2, x.3), (0.0, 1.0));
        }
        let wide = star.draw_mesh(
            SpriteDrawMode::Adaptive(1f32.to_bits()),
            [15.0, 0.8],
            [1.0; 4],
        );
        assert_eq!(wide.positions.len(), 10 * 4);
    }

    #[test]
    fn borders_wider_than_the_size_shrink_in_proportion() {
        let m = window().draw_mesh(SpriteDrawMode::Sliced, [62.0 / 85.0, 2.0], [1.0; 4]);
        let xs: Vec<f32> = m.positions.iter().map(|p| p[0]).collect();
        let max = xs.iter().copied().fold(f32::MIN, f32::max);
        assert!((max - 31.0 / 85.0).abs() < 1e-6);
        assert!(xs.iter().all(|x| x.abs() <= 31.0 / 85.0 + 1e-6));
    }
}
