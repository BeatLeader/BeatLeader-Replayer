use super::{MeshData, SpriteData, SubMesh};

const KEEP: i64 = 0;
const ZERO: i64 = 1;
const REPLACE: i64 = 2;
const EQUAL: i64 = 3;
const ALWAYS: i64 = 8;
const COLOR_ALL: i64 = 15;

/// StencilMaterial.Add's settings: StencilOp, CompareFunction and ColorWriteMask as Unity's enums.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stencil {
    pub id: i64,
    pub op: i64,
    pub comp: i64,
    pub color_mask: i64,
    pub read_mask: i64,
    pub write_mask: i64,
}

/// The properties StencilMaterial.Add needs on the shader, else it keeps the material.
pub const STENCIL_PROPERTIES: [&str; 6] = [
    "_Stencil",
    "_StencilOp",
    "_StencilComp",
    "_StencilReadMask",
    "_StencilWriteMask",
    "_ColorMask",
];

impl Stencil {
    pub fn keeps_material(&self) -> bool {
        self.id <= 0 && self.color_mask == COLOR_ALL
    }

    pub fn alpha_clip(&self) -> bool {
        self.op != KEEP && self.write_mask > 0
    }

    /// Mask.GetModifiedMaterial: the masking graphic's stencil, then its pop's (drawn after its
    /// children); none from depth 8 on.
    pub fn mask(depth: u32, show_graphic: bool) -> Option<(Stencil, Stencil)> {
        if depth >= 8 {
            return None;
        }
        let color_mask = if show_graphic { COLOR_ALL } else { 0 };
        let bit = 1i64 << depth;
        if bit == 1 {
            let write = |op, color_mask| Stencil {
                id: 1,
                op,
                comp: ALWAYS,
                color_mask,
                read_mask: 255,
                write_mask: 255,
            };
            return Some((write(REPLACE, color_mask), write(ZERO, 0)));
        }
        let nested = |id, color_mask| Stencil {
            id,
            op: REPLACE,
            comp: EQUAL,
            color_mask,
            read_mask: bit - 1,
            write_mask: bit | (bit - 1),
        };
        Some((nested(bit | (bit - 1), color_mask), nested(bit - 1, 0)))
    }

    /// MaskableGraphic.GetModifiedMaterial for a graphic inside `depth` masks.
    pub fn masked(depth: u32) -> Option<Stencil> {
        let bits = (1i64 << depth.min(31)) - 1;
        (depth > 0).then_some(Stencil {
            id: bits,
            op: KEEP,
            comp: EQUAL,
            color_mask: COLOR_ALL,
            read_mask: bits,
            write_mask: 0,
        })
    }

    pub fn floats(&self) -> [(&'static str, f32); 7] {
        [
            ("_Stencil", self.id as f32),
            ("_StencilOp", self.op as f32),
            ("_StencilComp", self.comp as f32),
            ("_StencilReadMask", self.read_mask as f32),
            ("_StencilWriteMask", self.write_mask as f32),
            ("_ColorMask", self.color_mask as f32),
            ("_UseUIAlphaClip", self.alpha_clip() as i32 as f32),
        ]
    }
}

/// Color to Color32.
pub fn color32(c: [f32; 4]) -> [f32; 4] {
    c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() / 255.0)
}

/// Image.GenerateSimpleSprite over `rect` (x, y, width, height) around the RectTransform's
/// `pivot`; without a sprite Graphic.OnPopulateMesh. Vertices bottom-left, top-left, top-right,
/// bottom-right with VertexHelper's default normal and tangent.
pub fn simple_quad(
    name: &str,
    rect: [f32; 4],
    pivot: [f32; 2],
    sprite: Option<&SpriteData>,
    preserve_aspect: bool,
    color: [f32; 4],
) -> MeshData {
    let [mut x, mut y, mut w, mut h] = rect;
    let (dims, uv) = match sprite {
        Some(s) => {
            let size = [s.rect[2], s.rect[3]];
            if preserve_aspect && size[0] * size[0] + size[1] * size[1] > 0.0 {
                let (sprite_aspect, rect_aspect) = (size[0] / size[1], w / h);
                if sprite_aspect > rect_aspect {
                    let old = h;
                    h = w / sprite_aspect;
                    y += (old - h) * pivot[1];
                } else {
                    let old = w;
                    w = h * sprite_aspect;
                    x += (old - w) * pivot[0];
                }
            }
            let [pl, pb, pr, pt] = s.padding();
            let (sw, sh) = (size[0].round(), size[1].round());
            (
                [pl / sw, pb / sh, (sw - pr) / sw, (sh - pt) / sh],
                s.outer_uv(),
            )
        }
        None => ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]),
    };
    let (x0, y0, x1, y1) = (
        x + w * dims[0],
        y + h * dims[1],
        x + w * dims[2],
        y + h * dims[3],
    );
    let mut m = MeshData {
        name: name.to_string(),
        uvs: vec![Vec::new(); 8],
        ..Default::default()
    };
    for (px, py, u, v) in [
        (x0, y0, uv[0], uv[1]),
        (x0, y1, uv[0], uv[3]),
        (x1, y1, uv[2], uv[3]),
        (x1, y0, uv[2], uv[1]),
    ] {
        m.positions.push([px, py, 0.0]);
        m.normals.push([0.0, 0.0, -1.0]);
        m.tangents.push([1.0, 0.0, 0.0, -1.0]);
        m.colors.push(color);
        m.uvs[0].push([u, v, 0.0, 0.0]);
    }
    m.indices = vec![0, 1, 2, 2, 3, 0];
    m.vertex_count = 4;
    m.submeshes.push(SubMesh {
        first_index: 0,
        index_count: 6,
        topology: 0,
        base_vertex: 0,
    });
    m
}

/// The UVs [`simple_quad`]'s mapping reaches at the rect's edges (u left, v bottom, u right, v
/// top): two sprites with equal ones draw alike on one quad.
pub fn rect_uv(sprite: Option<&SpriteData>) -> [f32; 4] {
    let Some(s) = sprite else {
        return [0.0, 0.0, 1.0, 1.0];
    };
    let [pl, pb, pr, pt] = s.padding();
    let (sw, sh) = (s.rect[2].round(), s.rect[3].round());
    let uv = s.outer_uv();
    let edges = |low: f32, high: f32, u0: f32, u1: f32| {
        let span = high - low;
        if span == 0.0 {
            return (u0, u1);
        }
        let slope = (u1 - u0) / span;
        (u0 - low * slope, u0 + (1.0 - low) * slope)
    };
    let (u0, u1) = edges(pl / sw, (sw - pr) / sw, uv[0], uv[2]);
    let (v0, v1) = edges(pb / sh, (sh - pt) / sh, uv[1], uv[3]);
    [u0, v0, u1, v1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_top_level_mask_writes_one_and_its_pop_clears_it() {
        let (mask, pop) = Stencil::mask(0, false).unwrap();
        assert_eq!(
            (mask.id, mask.op, mask.comp, mask.color_mask),
            (1, REPLACE, ALWAYS, 0)
        );
        assert_eq!(
            (pop.id, pop.op, pop.comp, pop.color_mask),
            (1, ZERO, ALWAYS, 0)
        );
        assert!(mask.alpha_clip() && pop.alpha_clip());
        assert!(!Stencil::mask(0, true).unwrap().0.keeps_material());
    }

    #[test]
    fn nested_masks_test_the_bits_below() {
        let (mask, pop) = Stencil::mask(2, true).unwrap();
        assert_eq!((mask.id, mask.read_mask, mask.write_mask), (7, 3, 7));
        assert_eq!((pop.id, pop.comp, pop.color_mask), (3, EQUAL, 0));
        assert!(Stencil::mask(8, true).is_none());
    }

    #[test]
    fn masked_graphics_test_without_writing() {
        assert_eq!(Stencil::masked(0), None);
        let s = Stencil::masked(1).unwrap();
        assert_eq!(
            (s.id, s.op, s.comp, s.read_mask, s.write_mask),
            (1, KEEP, EQUAL, 1, 0)
        );
        assert!(!s.alpha_clip());
        assert_eq!(Stencil::masked(3).unwrap().id, 7);
    }

    #[test]
    fn color32_rounds() {
        assert_eq!(color32([0.0, 0.0, 0.0, 0.5019608])[3], 128.0 / 255.0);
        assert_eq!(
            color32([0.754717, 2.0, -1.0, 1.0]),
            [192.0 / 255.0, 1.0, 0.0, 1.0]
        );
    }

    #[test]
    fn a_quad_without_a_sprite_spans_the_rect() {
        let m = simple_quad(
            "q",
            [-150.0, -40.0, 300.0, 80.0],
            [0.5; 2],
            None,
            false,
            [1.0; 4],
        );
        assert_eq!(m.positions[0], [-150.0, -40.0, 0.0]);
        assert_eq!(m.positions[2], [150.0, 40.0, 0.0]);
        assert_eq!(m.uvs[0][1], [0.0, 1.0, 0.0, 0.0]);
        assert_eq!(m.indices, vec![0, 1, 2, 2, 3, 0]);
    }

    #[test]
    fn a_tight_sprite_insets_by_its_padding_and_keeps_its_aspect() {
        let sprite = SpriteData {
            name: "s".into(),
            texture: Some((0, 1)),
            texture_size: [128.0, 64.0],
            rect: [0.0, 0.0, 64.0, 64.0],
            texture_rect: [64.0, 0.0, 32.0, 64.0],
            texture_rect_offset: [16.0, 0.0],
            border: [0.0; 4],
            pixels_per_unit: 100.0,
            pivot: [0.5, 0.5],
            uv_transform: [0.0; 4],
            mesh: MeshData::default(),
        };
        let m = simple_quad(
            "q",
            [-100.0, -50.0, 200.0, 100.0],
            [0.5; 2],
            Some(&sprite),
            true,
            [1.0; 4],
        );
        assert_eq!(m.positions[0], [-25.0, -50.0, 0.0]);
        assert_eq!(m.positions[2], [25.0, 50.0, 0.0]);
        assert_eq!(m.uvs[0][0], [0.5, 0.0, 0.0, 0.0]);
        assert_eq!(m.uvs[0][2], [0.75, 1.0, 0.0, 0.0]);
        assert_eq!(rect_uv(Some(&sprite)), [0.375, 0.0, 0.875, 1.0]);
    }

    #[test]
    fn a_tight_sprite_spanning_its_texture_maps_like_a_whole_one() {
        let sprite = SpriteData {
            name: "s".into(),
            texture: Some((0, 1)),
            texture_size: [64.0, 64.0],
            rect: [0.0, 0.0, 64.0, 64.0],
            texture_rect: [16.0, 0.0, 32.0, 48.0],
            texture_rect_offset: [16.0, 0.0],
            border: [0.0; 4],
            pixels_per_unit: 100.0,
            pivot: [0.5, 0.5],
            uv_transform: [0.0; 4],
            mesh: MeshData::default(),
        };
        assert_eq!(rect_uv(Some(&sprite)), rect_uv(None));
    }
}
