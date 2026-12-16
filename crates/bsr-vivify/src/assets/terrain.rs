use super::{MeshData, SubMesh};
use crate::{AssetBundle, Error, ObjRef};

/// The int16 heightmap sample that stands for the full `scale[1]`.
const MAX_HEIGHT: f32 = 32766.0;
/// The finest patch of the quadtree: 16 x 16 quads.
const PATCH: usize = 16;

/// A TerrainData's heightmap: `heights[z * resolution + x]` in 0..1 of `scale[1]`, the samples
/// `scale[0]` (x) and `scale[2]` (z) apart.
#[derive(Debug, Clone)]
pub struct Heightmap {
    pub name: String,
    pub resolution: usize,
    pub scale: [f32; 3],
    pub heights: Vec<f32>,
    /// m_Holes holds data: holes are not cut
    pub holes: bool,
}

impl Heightmap {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<Heightmap, Error> {
        let td = ab.read(r)?;
        let hm = td
            .get("m_Heightmap")
            .ok_or_else(|| Error::Format("terrain data without m_Heightmap".into()))?;
        let resolution = hm.int("m_Resolution").max(0) as usize;
        let heights: Vec<f32> = hm
            .array("m_Heights")
            .iter()
            .map(|v| v.as_i64() as f32 / MAX_HEIGHT)
            .collect();
        if resolution < 2 || heights.len() != resolution * resolution {
            return Err(Error::Format(format!(
                "terrain heightmap: {} samples for resolution {resolution}",
                heights.len()
            )));
        }
        Ok(Heightmap {
            name: td.string("m_Name").to_string(),
            resolution,
            scale: hm.get("m_Scale").map_or([1.0; 3], |v| v.vec3()),
            heights,
            holes: !hm.bytes("m_Holes").is_empty(),
        })
    }

    /// The terrain's size in local units: x, height range, z.
    pub fn size(&self) -> [f32; 3] {
        let n = (self.resolution - 1) as f32;
        [self.scale[0] * n, self.scale[1], self.scale[2] * n]
    }

    fn at(&self, x: usize, z: usize) -> f32 {
        self.heights[z * self.resolution + x]
    }

    /// Height in local units.
    pub fn height(&self, x: usize, z: usize) -> f32 {
        self.at(x, z) * self.scale[1]
    }

    /// Unity's CalculateNormalSobelRespectingNeighbors without connected neighbours: samples past
    /// a border repeat it, which halves the slope there.
    pub fn normal(&self, x: usize, z: usize) -> [f32; 3] {
        let last = self.resolution as isize - 1;
        let h = |dx: isize, dz: isize| {
            let c = |v: usize, d: isize| (v as isize + d).clamp(0, last) as usize;
            self.height(c(x, dx), c(z, dz))
        };
        let gx = (h(1, -1) + 2.0 * h(1, 0) + h(1, 1) - h(-1, -1) - 2.0 * h(-1, 0) - h(-1, 1))
            / self.scale[0];
        let gz = (h(-1, 1) + 2.0 * h(0, 1) + h(1, 1) - h(-1, -1) - 2.0 * h(0, -1) - h(1, -1))
            / self.scale[2];
        let inv = 1.0 / (gx * gx + 64.0 + gz * gz).sqrt();
        [-gx * inv, 8.0 * inv, -gz * inv]
    }

    /// The largest vertical error (local units) of drawing the square of `size` quads at (x0, z0)
    /// with every `step`-th sample.
    fn error(&self, x0: usize, z0: usize, size: usize, step: usize) -> f32 {
        let mut worst = 0f32;
        for z in z0..=z0 + size {
            for x in x0..=x0 + size {
                let (cx, cz) = (x0 + (x - x0) / step * step, z0 + (z - z0) / step * step);
                let (fx, fz) = ((x - cx) as f32 / step as f32, (z - cz) as f32 / step as f32);
                let (nx, nz) = ((cx + step).min(x0 + size), (cz + step).min(z0 + size));
                let h00 = self.height(cx, cz);
                let h11 = self.height(nx, nz);
                // the quad's diagonal runs from (cx, cz) to (nx, nz)
                let interp = if fz >= fx {
                    h00 + fz * (self.height(cx, nz) - h00) + fx * (h11 - self.height(cx, nz))
                } else {
                    h00 + fx * (self.height(nx, cz) - h00) + fz * (h11 - self.height(nx, cz))
                };
                worst = worst.max((self.height(x, z) - interp).abs());
            }
        }
        worst
    }

    /// The local-space distance from `eye` to the box of the finest patch (px, pz).
    pub fn patch_distance(&self, px: usize, pz: usize, eye: [f32; 3]) -> f32 {
        let (x0, z0) = (px * PATCH, pz * PATCH);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for z in z0..=z0 + PATCH {
            for x in x0..=x0 + PATCH {
                lo = lo.min(self.height(x, z));
                hi = hi.max(self.height(x, z));
            }
        }
        let gap = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
        let dx = gap(
            eye[0],
            x0 as f32 * self.scale[0],
            (x0 + PATCH) as f32 * self.scale[0],
        );
        let dy = gap(eye[1], lo, hi);
        let dz = gap(
            eye[2],
            z0 as f32 * self.scale[2],
            (z0 + PATCH) as f32 * self.scale[2],
        );
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    /// Per finest patch: the largest step (1 .. 16) that keeps the surface within
    /// `tolerance(px, pz)` (local units) of the full heightmap.
    pub fn patch_steps(&self, tolerance: &dyn Fn(usize, usize) -> f32) -> Vec<usize> {
        let patches = (self.resolution - 1) / PATCH;
        let mut steps = Vec::with_capacity(patches * patches);
        for pz in 0..patches {
            for px in 0..patches {
                let tol = tolerance(px, pz);
                let mut step = 1;
                while step < PATCH && self.error(px * PATCH, pz * PATCH, PATCH, step * 2) <= tol {
                    step *= 2;
                }
                steps.push(step);
            }
        }
        steps
    }

    /// The surface as a mesh in the terrain's local space: per finest patch a grid at its step;
    /// a patch edge shared with a coarser patch follows that patch's samples (no cracks).
    /// Unity's UVs: 0..1 across the terrain.
    pub fn mesh(&self, tolerance: &dyn Fn(usize, usize) -> f32) -> Result<MeshData, Error> {
        let quads = self.resolution - 1;
        if !quads.is_multiple_of(PATCH) {
            return Err(Error::Format(format!(
                "terrain heightmap resolution {} is not 16k + 1",
                self.resolution
            )));
        }
        let patches = quads / PATCH;
        let steps = self.patch_steps(tolerance);
        let step_at = |px: isize, pz: isize| -> usize {
            if px < 0 || pz < 0 || px >= patches as isize || pz >= patches as isize {
                1
            } else {
                steps[pz as usize * patches + px as usize]
            }
        };
        let mut m = MeshData {
            name: format!("terrain {}", self.name),
            uvs: vec![Vec::new(); 8],
            ..Default::default()
        };
        for pz in 0..patches {
            for px in 0..patches {
                let s = steps[pz * patches + px];
                let (ipx, ipz) = (px as isize, pz as isize);
                // the step each edge's samples follow: left, right, near, far
                let edge = [
                    s.max(step_at(ipx - 1, ipz)),
                    s.max(step_at(ipx + 1, ipz)),
                    s.max(step_at(ipx, ipz - 1)),
                    s.max(step_at(ipx, ipz + 1)),
                ];
                let (x0, z0) = (px * PATCH, pz * PATCH);
                let n = PATCH / s + 1;
                let base = m.positions.len() as u32;
                for j in 0..n {
                    for i in 0..n {
                        let (x, z) = (x0 + i * s, z0 + j * s);
                        let h = if i == 0 || i == n - 1 {
                            self.edge_height(x, z0, z, edge[if i == 0 { 0 } else { 1 }], false)
                        } else if j == 0 || j == n - 1 {
                            self.edge_height(z, x0, x, edge[if j == 0 { 2 } else { 3 }], true)
                        } else {
                            self.height(x, z)
                        };
                        m.positions
                            .push([x as f32 * self.scale[0], h, z as f32 * self.scale[2]]);
                        m.normals.push(self.normal(x, z));
                        m.uvs[0].push([x as f32 / quads as f32, z as f32 / quads as f32, 0.0, 0.0]);
                    }
                }
                for j in 0..n as u32 - 1 {
                    for i in 0..n as u32 - 1 {
                        let v00 = base + j * n as u32 + i;
                        let (v10, v01, v11) = (v00 + 1, v00 + n as u32, v00 + n as u32 + 1);
                        // clockwise seen from above (Unity's front faces)
                        m.indices.extend_from_slice(&[v00, v01, v11, v00, v11, v10]);
                    }
                }
            }
        }
        m.vertex_count = m.positions.len();
        m.submeshes.push(SubMesh {
            first_index: 0,
            index_count: m.indices.len() as u32,
            topology: 0,
            base_vertex: 0,
        });
        let (lo, hi) = m
            .positions
            .iter()
            .fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                    [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
                )
            });
        m.bounds = (
            std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0),
            std::array::from_fn(|k| (hi[k] - lo[k]) / 2.0),
        );
        Ok(m)
    }

    #[cfg(test)]
    fn synthetic(resolution: usize, f: impl Fn(usize, usize) -> f32) -> Heightmap {
        Heightmap {
            name: "test".into(),
            resolution,
            scale: [0.5, 10.0, 0.25],
            heights: (0..resolution * resolution)
                .map(|k| f(k % resolution, k / resolution))
                .collect(),
            holes: false,
        }
    }

    /// A height on a patch edge drawn every `step` samples: `along` runs from the patch corner
    /// `start`; `across` is the edge's fixed coordinate (z when `x_edge`, else x).
    fn edge_height(
        &self,
        across: usize,
        start: usize,
        along: usize,
        step: usize,
        x_edge: bool,
    ) -> f32 {
        let k = along - start;
        let (a, b) = (
            start + k / step * step,
            (start + k / step * step + step).min(self.resolution - 1),
        );
        let f = if b > a {
            (along - a) as f32 / (b - a) as f32
        } else {
            0.0
        };
        let (ha, hb) = if x_edge {
            (self.height(a, across), self.height(b, across))
        } else {
            (self.height(across, a), self.height(across, b))
        };
        ha + f * (hb - ha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarse_patches_meet_fine_ones_without_cracks() {
        // bumpy everywhere around the first patch; only that patch keeps its detail
        let h = Heightmap::synthetic(33, |x, z| {
            if x <= 16 && z <= 16 {
                ((x as f32 * 0.9).sin() * (z as f32 * 0.7).cos()).abs() * 0.1
            } else {
                0.02
            }
        });
        let tolerance = |px: usize, pz: usize| if (px, pz) == (0, 0) { 0.001 } else { 100.0 };
        assert_eq!(h.patch_steps(&tolerance), vec![1, 16, 16, 16]);
        let m = h.mesh(&tolerance).unwrap();
        assert_eq!(m.vertex_count, 17 * 17 + 3 * 4);
        let mut at: std::collections::HashMap<(u32, u32), f32> = Default::default();
        for p in &m.positions {
            if let Some(y) = at.insert((p[0].to_bits(), p[2].to_bits()), p[1]) {
                assert_eq!(y, p[1], "two heights at {p:?}");
            }
        }
        // the fine patch's edge follows the coarse neighbour's straight line
        let (h0, h1) = (h.height(16, 0), h.height(16, 16));
        let mut on_edge = 0;
        for p in m.positions.iter().filter(|p| p[0] == 8.0 && p[2] < 4.0) {
            let t = p[2] / 4.0;
            assert!((p[1] - (h0 + t * (h1 - h0))).abs() < 1e-5, "{p:?}");
            on_edge += 1;
        }
        // 16 of the fine patch, the coarse patch's corner
        assert_eq!(on_edge, 17);
        for t in m.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| m.positions[t[k] as usize]);
            let (u, v) = ([b[0] - a[0], b[2] - a[2]], [c[0] - a[0], c[2] - a[2]]);
            // Unity's front face, clockwise seen from above: cross(b - a, c - a).y > 0
            assert!(u[1] * v[0] - u[0] * v[1] > 0.0);
        }
        assert_eq!((m.bounds.0[0], m.bounds.1[2]), (8.0, 4.0));
    }

    #[test]
    fn normals_lean_away_from_the_slope() {
        let h = Heightmap::synthetic(17, |x, _| x as f32 * 0.01);
        // 0.1 m up per 0.5 m along x
        let n = h.normal(8, 8);
        assert!(
            (n[0] + 0.2 / 1.04f32.sqrt()).abs() < 1e-6 && n[2].abs() < 1e-6,
            "{n:?}"
        );
        assert_eq!(h.size(), [8.0, 10.0, 4.0]);
        // the border repeats its sample: half the slope
        let n = h.normal(0, 8);
        assert!((n[0] + 0.1 / 1.01f32.sqrt()).abs() < 1e-6, "{n:?}");
    }

    #[test]
    fn normals_weigh_the_neighbouring_rows() {
        // a ramp along x only on the row above: Sobel weighs it 1 of 4
        let h = Heightmap::synthetic(17, |x, z| if z == 9 { x as f32 * 0.01 } else { 0.0 });
        let n = h.normal(8, 8);
        let l = (0.05f32 * 0.05 + 1.0 + 1.6 * 1.6).sqrt();
        assert!(
            (n[0] + 0.05 / l).abs() < 1e-6 && (n[2] + 1.6 / l).abs() < 1e-6,
            "{n:?}"
        );
    }
}
