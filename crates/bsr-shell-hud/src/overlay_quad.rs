#[derive(Clone, Copy, Debug)]
pub(crate) enum QuadKind {
    Glyph = 0,
    Solid = 1,
    Ring = 2,
    Panel = 3,
    Sprite = 4,
}

/// World space, Unity axes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OverlayQuad {
    pub origin: [f64; 3],
    pub edge_u: [f64; 3],
    pub edge_v: [f64; 3],
    pub kind: QuadKind,
    pub opacity: f64,
    pub uv: [f64; 4],
    pub color: [f64; 4],
    pub color2: [f64; 4],
    pub params: [f64; 4],
    /// Writes the bloom mask instead of clearing it.
    pub glow: bool,
}

impl Default for OverlayQuad {
    fn default() -> OverlayQuad {
        OverlayQuad {
            origin: [0.0; 3],
            edge_u: [0.0; 3],
            edge_v: [0.0; 3],
            kind: QuadKind::Glyph,
            opacity: 1.0,
            uv: [0.0; 4],
            color: [0.0; 4],
            color2: [0.0; 4],
            params: [0.0; 4],
            glow: false,
        }
    }
}

impl OverlayQuad {
    pub fn write(&self, out: &mut Vec<f64>) {
        let [x, y, z] = self.origin;
        out.extend_from_slice(&[x, y, z, f64::from(self.kind as u8)]);
        let [x, y, z] = self.edge_u;
        out.extend_from_slice(&[x, y, z, self.opacity]);
        let [x, y, z] = self.edge_v;
        out.extend_from_slice(&[x, y, z, if self.glow { 1.0 } else { 0.0 }]);
        out.extend_from_slice(&self.uv);
        out.extend_from_slice(&self.color);
        out.extend_from_slice(&self.color2);
        out.extend_from_slice(&self.params);
    }
}
