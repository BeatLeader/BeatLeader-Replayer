//! UGUI Graphics and TextMeshPro: an Animator's colour rebuilds the mesh with new vertex colours,
//! its m_Sprite swaps the CanvasRenderer's texture.

use super::*;

/// A node's animated Graphic values: colour components (gamma), the sprite's texture, the
/// SpriteRenderer's sprite.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct GraphicValues {
    pub(super) color: [Option<f32>; 4],
    pub(super) sprite: Option<usize>,
    pub(super) frame: Option<u32>,
}

pub(super) struct GraphicMesh {
    instance: usize,
    node: usize,
    renderer: usize,
    mesh: usize,
    vertices: Vec<u8>,
    written: Option<[f32; 4]>,
}

const COLOR_OFFSET: usize = 40;

impl VivifyRenderer {
    pub(super) fn graphic_mesh(
        &mut self,
        device: &wgpu::Device,
        instance: usize,
        node: usize,
        renderer: usize,
        mesh: usize,
    ) -> usize {
        let Some(m) = self.pack.tables.meshes.get(mesh) else {
            return mesh;
        };
        let vertices = self.pack.blob(m.vertices).to_vec();
        if vertices.is_empty() {
            return mesh;
        }
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vivify graphic vertices"),
            size: (vertices.len() as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT),
            usage: wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shared = &self.meshes[mesh];
        let copy = GpuMesh {
            vertex_buffer,
            index_buffer: shared.index_buffer.clone(),
            submeshes: shared.submeshes.clone(),
            bounds: shared.bounds,
            index_count: shared.index_count,
        };
        self.meshes.push(copy);
        let own = self.meshes.len() - 1;
        self.graphic_meshes.push(GraphicMesh {
            instance,
            node,
            renderer,
            mesh: own,
            vertices,
            written: None,
        });
        own
    }

    pub(super) fn update_graphic_meshes(&mut self, queue: &wgpu::Queue) {
        for gm in self.graphic_meshes.iter_mut() {
            if !self.active.get(gm.instance).copied().unwrap_or(false) {
                continue;
            }
            let inst = &self.instances[gm.instance];
            let Some(g) = inst.nodes[gm.node].renderers[gm.renderer].graphic.as_ref() else {
                continue;
            };
            let values = inst.graphics.get(gm.node).copied().unwrap_or_default();
            let color: [f32; 4] = std::array::from_fn(|k| values.color[k].unwrap_or(g.color[k]));
            let vertex_color = g.vertex_color(color);
            if gm.written == Some(vertex_color) {
                continue;
            }
            let bytes: &[u8] = bytemuck::cast_slice(&vertex_color);
            for v in gm.vertices.as_chunks_mut::<{ STRIDE as usize }>().0 {
                v[COLOR_OFFSET..COLOR_OFFSET + 16].copy_from_slice(bytes);
            }
            queue.write_buffer(&self.meshes[gm.mesh].vertex_buffer, 0, &gm.vertices);
            gm.written = Some(vertex_color);
        }
    }

    pub(super) fn sprite_material(inst: &Instance, d: &Draw) -> Option<usize> {
        if d.slot != 0 {
            return None;
        }
        let texture = inst.graphics.get(d.node)?.sprite?;
        let g = inst.nodes[d.node]
            .renderers
            .get(d.renderer)?
            .graphic
            .as_ref()?;
        g.sprites
            .iter()
            .find(|(t, _)| *t == texture)
            .map(|(_, m)| *m)
    }

    pub(super) fn renderer_frame<'a>(
        inst: &Instance,
        node: usize,
        r: &'a pack::Renderer,
    ) -> Option<&'a pack::SpriteFrame> {
        match inst.graphics.get(node).and_then(|g| g.frame) {
            Some(id) => r.frames.iter().find(|f| f.sprite == id),
            None => r.frames.first(),
        }
    }

    /// A canvas's draws sort as one renderer at its root, in the canvas's order.
    pub(super) fn canvas_place(&self, di: usize) -> Option<(usize, usize, u32)> {
        let d = &self.draws[di];
        let r = self.instances[d.instance].nodes[d.node]
            .renderers
            .get(d.renderer)?;
        r.canvas.map(|c| (d.instance, c.root, c.order))
    }
}
