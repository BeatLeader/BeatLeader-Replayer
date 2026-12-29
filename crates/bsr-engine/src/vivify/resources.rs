use super::*;

pub(super) struct GpuMesh {
    pub(super) vertex_buffer: wgpu::Buffer,
    pub(super) index_buffer: wgpu::Buffer,
    pub(super) submeshes: Vec<(u32, u32, i32)>,
    /// the vertices' local box (center, extent)
    pub(super) bounds: (Vec3, Vec3),
    pub(super) index_count: u32,
}

pub(super) struct GpuTexture {
    pub(super) view: wgpu::TextureView,
    pub(super) sampler: wgpu::Sampler,
    pub(super) size: [u32; 2],
    pub(super) dim: TextureDimension,
    pub(super) target: Option<crate::vivify::video::RenderTarget>,
}

pub(super) struct GpuProgram {
    pub(super) vertex: wgpu::ShaderModule,
    pub(super) fragment: wgpu::ShaderModule,
    pub(super) bind_group_layout: wgpu::BindGroupLayout,
    pub(super) layout: wgpu::PipelineLayout,
    pub(super) bindings: Vec<u32>,
    pub(super) geometry: Option<GeometryPrepass>,
}

pub(super) struct Defaults {
    pub(super) white: GpuTexture,
    pub(super) black: GpuTexture,
    pub(super) red: GpuTexture,
    pub(super) gray: GpuTexture,
    pub(super) linear_gray: GpuTexture,
    pub(super) bump: GpuTexture,
    pub(super) black_cube: GpuTexture,
    pub(super) gray_cube: GpuTexture,
    pub(super) d3: GpuTexture,
    pub(super) array: GpuTexture,
    pub(super) cutout: GpuTexture,
    pub(super) depth: wgpu::TextureView,
    pub(super) depth_cube: wgpu::TextureView,
    pub(super) shadow_sampler: wgpu::Sampler,
}

pub(super) fn texture_1x1(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    rgba: [u8; 4],
    format: wgpu::TextureFormat,
    dim: TextureDimension,
    sampler: &wgpu::Sampler,
) -> GpuTexture {
    let (layers, dimension, view_dim) = match dim {
        TextureDimension::Cube | TextureDimension::CubeArray => (
            6,
            wgpu::TextureDimension::D2,
            wgpu::TextureViewDimension::Cube,
        ),
        TextureDimension::D3 => (
            1,
            wgpu::TextureDimension::D3,
            wgpu::TextureViewDimension::D3,
        ),
        TextureDimension::D2Array => (
            1,
            wgpu::TextureDimension::D2,
            wgpu::TextureViewDimension::D2Array,
        ),
        TextureDimension::D2 => (
            1,
            wgpu::TextureDimension::D2,
            wgpu::TextureViewDimension::D2,
        ),
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify default"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let data: Vec<u8> = (0..layers).flat_map(|_| rgba).collect();
    queue.write_texture(
        tex.as_image_copy(),
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(view_dim),
        ..Default::default()
    });
    GpuTexture {
        view,
        sampler: sampler.clone(),
        size: [1, 1],
        dim,
        target: None,
    }
}

/// The game's global `_CutoutTex`: Alpha8 samples as (0, 0, 0, a) on D3D.
pub(super) fn cutout_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> GpuTexture {
    let n = crate::objects::noise::SIZE as u32;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify _CutoutTex"),
        size: wgpu::Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: n,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let data: Vec<u8> = crate::objects::noise::cutout_volume()
        .into_iter()
        .flat_map(|a| [0, 0, 0, a])
        .collect();
    queue.write_texture(
        tex.as_image_copy(),
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * n),
            rows_per_image: Some(n),
        },
        tex.size(),
    );
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify _CutoutTex"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    GpuTexture {
        view: tex.create_view(&Default::default()),
        sampler,
        size: [n, n],
        dim: TextureDimension::D3,
        target: None,
    }
}

pub(super) fn upload_mesh(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    vertices: &[u8],
    indices: &[u8],
    submeshes: Vec<(u32, u32, i32)>,
) -> GpuMesh {
    let v = if vertices.is_empty() {
        vec![0u8; STRIDE as usize]
    } else {
        vertices.to_vec()
    };
    let i = if indices.is_empty() {
        vec![0u8; 12]
    } else {
        indices.to_vec()
    };
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for c in v.chunks_exact(STRIDE as usize) {
        let f = |k: usize| f32::from_le_bytes([c[4 * k], c[4 * k + 1], c[4 * k + 2], c[4 * k + 3]]);
        let p = Vec3::new(f(0), f(1), f(2));
        if p.is_finite() {
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    let bounds = if lo.cmple(hi).all() {
        ((lo + hi) * 0.5, (hi - lo) * 0.5)
    } else {
        (Vec3::ZERO, Vec3::ZERO)
    };
    // STORAGE: a geometry program's vertex module pulls them
    GpuMesh {
        vertex_buffer: crate::shared_assets::buffer(
            device,
            queue,
            "vivify vertices",
            &v,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE,
        ),
        index_buffer: crate::shared_assets::buffer(
            device,
            queue,
            "vivify indices",
            &i,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::STORAGE,
        ),
        submeshes,
        bounds,
        index_count: (indices.len() / 4) as u32,
    }
}

pub(super) fn builtin_mesh(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    path_id: i64,
) -> Option<GpuMesh> {
    let (vb, ib) = builtin_mesh_data(path_id)?;
    let count = ib.len() as u32;
    Some(upload_mesh(
        device,
        queue,
        bytemuck::cast_slice(&vb),
        bytemuck::cast_slice(&ib),
        vec![(0, count, 0)],
    ))
}

pub(super) fn builtin_mesh_data(path_id: i64) -> Option<(Vec<f32>, Vec<u32>)> {
    let shape = match path_id {
        10202 => "Cube",
        10206 => "Cylinder",
        10207 => "Sphere",
        10208 => "Capsule",
        10209 => "Plane",
        10210 => "Quad",
        _ => return None,
    };
    let prims = crate::env::primitives::primitives();
    let k = bsr_game::lights::environment::GEOMETRY_TYPES
        .iter()
        .position(|s| *s == shape)?;
    let (first_vertex, first_index, count) = prims.ranges[k];
    let next_vertex = prims
        .ranges
        .iter()
        .map(|r| r.0)
        .filter(|&v| v > first_vertex)
        .min()
        .unwrap_or((prims.vertices.len() / 68) as u32);
    let f = |b: &[u8], o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mut vb: Vec<f32> = Vec::new();
    for v in first_vertex..next_vertex {
        let b = &prims.vertices[v as usize * 68..v as usize * 68 + 68];
        let mut x = [0f32; 46];
        x[0..3].copy_from_slice(&[f(b, 0), f(b, 4), f(b, 8)]);
        x[3..6].copy_from_slice(&[f(b, 12), f(b, 16), f(b, 20)]);
        x[6..10].copy_from_slice(&[f(b, 24), f(b, 28), f(b, 32), f(b, 36)]);
        x[10..14].copy_from_slice(&[1.0; 4]);
        x[14..18].copy_from_slice(&[f(b, 44), f(b, 48), 0.0, 1.0]);
        x[18..22].copy_from_slice(&[f(b, 52), f(b, 56), 0.0, 1.0]);
        for k in 2..8 {
            x[14 + 4 * k + 3] = 1.0;
        }
        vb.extend_from_slice(&x);
    }
    let ib: Vec<u32> = prims.indices[first_index as usize..(first_index + count) as usize]
        .iter()
        .map(|&i| i as u32)
        .collect();
    Some((vb, ib))
}

pub(super) fn texture_fits(
    t: &bsr_vivify::pack::Texture,
    limits: &wgpu::Limits,
    bc: bool,
) -> Result<(), String> {
    let max = if t.depth > 0 {
        limits.max_texture_dimension_3d
    } else {
        limits.max_texture_dimension_2d
    };
    if t.width.max(t.height).max(t.depth) > max {
        return Err(format!(
            ": {}x{} is over this device's largest texture ({max})",
            t.width, t.height
        ));
    }
    if t.layers > limits.max_texture_array_layers {
        return Err(format!(
            ": {} array layers, over this device's {}",
            t.layers, limits.max_texture_array_layers
        ));
    }
    if t.format.block_compressed() && !bc {
        return Err(": no BC support".to_string());
    }
    if t.format.block_compressed() && t.depth > 0 {
        return Err(": a block-compressed Texture3D".to_string());
    }
    Ok(())
}

pub(super) fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pack: &Pack,
    t: &bsr_vivify::pack::Texture,
    bc: bool,
) -> Option<GpuTexture> {
    // WebGPU's 3D BC textures need texture-compression-bc-sliced-3d
    if t.format.block_compressed() && (!bc || t.depth > 0) {
        return None;
    }
    let format = texture_format(t);
    let faces = t.faces.max(1);
    let layers = if t.depth > 0 {
        t.depth
    } else if t.layers > 0 {
        t.layers
    } else {
        faces
    };
    let target = match &t.render_target {
        Some(rt) if rt.color_format == 0 && rt.depth_bits > 0 => {
            Some(depth_render_target(device, t))
        }
        Some(rt) => Some(crate::vivify::video::create_target(
            device, pack, t, rt, format,
        )?),
        None => None,
    };
    let tex = match &target {
        Some(rt) => rt.color.clone(),
        None => device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vivify texture"),
            size: wgpu::Extent3d {
                width: t.width,
                height: t.height,
                depth_or_array_layers: layers,
            },
            mip_level_count: t.mips.max(1),
            sample_count: 1,
            dimension: if t.depth > 0 {
                wgpu::TextureDimension::D3
            } else {
                wgpu::TextureDimension::D2
            },
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }),
    };
    for l in &t.levels {
        let slices = if t.depth > 0 {
            (t.depth >> l.level).max(1)
        } else {
            1
        };
        let data = pack.blob(l.data);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: l.level,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: l.face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(l.bytes_per_row),
                rows_per_image: Some(l.rows),
            },
            wgpu::Extent3d {
                width: l.width,
                height: l.height,
                depth_or_array_layers: slices,
            },
        );
        crate::gpu::staged(queue, data.len());
    }
    let (dim, view_dim) = if t.depth > 0 {
        (TextureDimension::D3, wgpu::TextureViewDimension::D3)
    } else if t.layers > 0 {
        (
            TextureDimension::D2Array,
            wgpu::TextureViewDimension::D2Array,
        )
    } else if faces == 6 {
        (TextureDimension::Cube, wgpu::TextureViewDimension::Cube)
    } else {
        (TextureDimension::D2, wgpu::TextureViewDimension::D2)
    };
    let view = tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(view_dim),
        ..Default::default()
    });
    let sampler = texture_sampler(device, t);
    Some(GpuTexture {
        view,
        sampler,
        size: [t.width, t.height],
        dim,
        target,
    })
}

pub(super) fn texture_format(t: &bsr_vivify::pack::Texture) -> wgpu::TextureFormat {
    use wgpu::TextureFormat as F;
    let srgb = t.srgb;
    let pick = |lin: F, s: F| if srgb { s } else { lin };
    match t.format {
        TextureFormat::Bc1 => pick(F::Bc1RgbaUnorm, F::Bc1RgbaUnormSrgb),
        TextureFormat::Bc3 => pick(F::Bc3RgbaUnorm, F::Bc3RgbaUnormSrgb),
        TextureFormat::Bc7 => pick(F::Bc7RgbaUnorm, F::Bc7RgbaUnormSrgb),
        TextureFormat::Bc4 => F::Bc4RUnorm,
        TextureFormat::Bc5 => F::Bc5RgUnorm,
        TextureFormat::Rgba8 => pick(F::Rgba8Unorm, F::Rgba8UnormSrgb),
        TextureFormat::Bgra8 => pick(F::Bgra8Unorm, F::Bgra8UnormSrgb),
        TextureFormat::R8 => F::R8Unorm,
        TextureFormat::Rg8 => F::Rg8Unorm,
        TextureFormat::Rgba16f => F::Rgba16Float,
        TextureFormat::Bc6h => F::Bc6hRgbUfloat,
    }
}

fn depth_render_target(
    device: &wgpu::Device,
    t: &bsr_vivify::pack::Texture,
) -> crate::vivify::video::RenderTarget {
    use wgpu::TextureFormat as F;
    let size = wgpu::Extent3d {
        width: t.width.max(1),
        height: t.height.max(1),
        depth_or_array_layers: 1,
    };
    let mk = |label, format, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let color = mk(
        "vivify depth render texture",
        F::R16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC,
    );
    let depth = mk(
        "vivify depth render texture depth",
        F::Depth32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    crate::vivify::video::RenderTarget {
        color,
        depth: Some(depth),
    }
}

pub(super) fn texture_sampler(
    device: &wgpu::Device,
    t: &bsr_vivify::pack::Texture,
) -> wgpu::Sampler {
    sampler_with_wrap(device, t, [t.wrap_u, t.wrap_v, t.wrap_w])
}

pub(super) fn sampler_with_wrap(
    device: &wgpu::Device,
    t: &bsr_vivify::pack::Texture,
    wrap: [i64; 3],
) -> wgpu::Sampler {
    let address = |m: i64| match m {
        1 => wgpu::AddressMode::ClampToEdge,
        2 | 3 => wgpu::AddressMode::MirrorRepeat,
        _ => wgpu::AddressMode::Repeat,
    };
    let linear = t.filter > 0;
    let filter = if linear {
        wgpu::FilterMode::Linear
    } else {
        wgpu::FilterMode::Nearest
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify sampler"),
        address_mode_u: address(wrap[0]),
        address_mode_v: address(wrap[1]),
        address_mode_w: address(wrap[2]),
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: if t.filter >= 2 {
            wgpu::MipmapFilterMode::Linear
        } else {
            wgpu::MipmapFilterMode::Nearest
        },
        anisotropy_clamp: if linear && t.filter >= 2 {
            (t.aniso.clamp(1, 16)) as u16
        } else {
            1
        },
        ..Default::default()
    })
}
