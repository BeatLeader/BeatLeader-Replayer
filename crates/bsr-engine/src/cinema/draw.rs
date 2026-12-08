use super::*;

impl Cinema {
    /// Only at full brightness (FadeHandlerUpdate activates the bodies at fade 1); their colour is
    /// OpaqueNeonLight's at black: the fog.
    pub fn encode_body<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let (Some(g), Some(m), Some(f), true) = (&self.gpu, &self.mesh, &self.fog, self.on) else {
            return;
        };
        if self.brightness < BODY_BRIGHTNESS {
            return;
        }
        self.draw_bodies(pass, g, m, f, &g.group, SLOT_BODY, SLOTS);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_bodies<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        g: &'p Gpu,
        m: &'p Mesh,
        f: &'p FogGroup,
        group: &'p wgpu::BindGroup,
        slot: usize,
        per: u64,
    ) {
        let mut set = false;
        for (k, (_, body)) in m.ranges.iter().enumerate() {
            let (Some((first, count)), true) = (body, self.drawn.get(k).copied().unwrap_or(false))
            else {
                continue;
            };
            if !set {
                pass.set_pipeline(&g.body_pipeline);
                pass.set_bind_group(1, &f.group, &[]);
                pass.set_vertex_buffer(0, m.buffer.slice(..));
                set = true;
            }
            pass.set_bind_group(0, group, &[slot_offset(k, slot, per)]);
            pass.draw(*first..*first + *count, 0..1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_screens<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        g: &'p Gpu,
        m: &'p Mesh,
        v: &'p VideoTexture,
        group: &'p wgpu::BindGroup,
        slot: usize,
        per: u64,
    ) {
        let mut set = false;
        for (k, ((first, count), _)) in m.ranges.iter().enumerate() {
            if !self.drawn.get(k).copied().unwrap_or(false) {
                continue;
            }
            if !set {
                pass.set_pipeline(&g.screen_pipeline);
                pass.set_bind_group(1, &v.group, &[]);
                pass.set_vertex_buffer(0, m.buffer.slice(..));
                set = true;
            }
            pass.set_bind_group(0, group, &[slot_offset(k, slot, per)]);
            pass.draw(*first..*first + *count, 0..1);
        }
    }

    pub(super) fn shows(&self) -> Option<(&Gpu, &Mesh, &VideoTexture)> {
        let (Some(g), Some(m), true) = (&self.gpu, &self.mesh, self.on) else {
            return None;
        };
        if self.brightness <= 0.0 {
            return None;
        }
        self.picture().map(|v| (g, m, v))
    }

    /// VideoShader draws in queue 3000, before ScreenDisplacementHD's GrabPass: the note-cut ring
    /// and the wall cores refract the screens.
    pub fn encode_before_grab<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        if let Some((g, m, v)) = self.shows() {
            self.draw_screens(pass, g, m, v, &g.group, SLOT_SCREEN, SLOTS);
        }
    }

    pub fn encode_mirror_body<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let (Some(g), Some(m), Some(f), true, true) =
            (&self.gpu, &self.mesh, &self.fog, self.on, self.mirror_on)
        else {
            return;
        };
        if self.brightness < BODY_BRIGHTNESS {
            return;
        }
        self.draw_bodies(pass, g, m, f, &g.group, SLOT_MIRROR_BODY, SLOTS);
    }

    pub fn encode_mirror<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        if !self.mirror_on {
            return;
        }
        if let Some((g, m, v)) = self.shows() {
            self.draw_screens(pass, g, m, v, &g.group, SLOT_MIRROR_SCREEN, SLOTS);
        }
    }

    pub fn encode_side<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let Some((g, m, v)) = self.shows() else {
            return;
        };
        if let (Some(f), true) = (&self.fog, self.brightness >= BODY_BRIGHTNESS) {
            self.draw_bodies(pass, g, m, f, &g.side_group, 1, SIDE_SLOTS);
        }
        self.draw_screens(pass, g, m, v, &g.side_group, 0, SIDE_SLOTS);
    }
}
