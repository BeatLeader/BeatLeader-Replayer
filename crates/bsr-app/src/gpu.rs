//! The device, the window's surface and the app's scene texture. D3D12 first (as Chrome's WebGPU on Windows), Vulkan
//! when no D3D12 adapter takes the surface, Metal on Apple. The engine renders into the scene texture (Bgra8Unorm drawn
//! through a Bgra8UnormSrgb view: what Chrome gives the page on Windows), copied byte for byte into the swapchain; it
//! keeps the last frame while the engine holds, as the page's canvas does.

use std::sync::Arc;

use bsr_engine::gpu::{Gpu, LimitsChoice};

/// The engine's frame format (the view it renders through).
pub const SCENE_VIEW: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
/// The scene texture's own format (its bytes copy 1:1 into a Bgra8Unorm swapchain).
pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// The shader compiler's DLL: `--dxc <path>`, else a dxcompiler.dll beside the exe (DXC by default when it ships with
/// the app), unless `--fxc`; None: FXC (wgpu's own, no DLL).
pub fn dxc_path(given: Option<&str>, fxc: bool) -> Option<String> {
    if fxc {
        return None;
    }
    if let Some(p) = given {
        return Some(p.to_owned());
    }
    let beside = std::env::current_exe()
        .ok()?
        .with_file_name("dxcompiler.dll");
    beside.is_file().then(|| beside.display().to_string())
}

/// D3D12's shader compiler: FXC unless `dxc` names a dxcompiler.dll.
fn instance_for(backends: wgpu::Backends, dxc: Option<&str>) -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    desc.backend_options.dx12.shader_compiler = match dxc {
        Some(path) => wgpu::Dx12Compiler::DynamicDxc {
            dxc_path: path.to_owned(),
        },
        None => wgpu::Dx12Compiler::Fxc,
    };
    wgpu::Instance::new(desc)
}

/// `window` None: offscreen.
pub fn open(
    window: Option<Arc<winit::window::Window>>,
    limits: LimitsChoice,
    vulkan_only: bool,
    dxc: Option<&str>,
) -> Result<(Gpu, Option<wgpu::Surface<'static>>), String> {
    let order: &[wgpu::Backends] = if vulkan_only {
        &[wgpu::Backends::VULKAN]
    } else if cfg!(windows) {
        &[wgpu::Backends::DX12, wgpu::Backends::VULKAN]
    } else if cfg!(target_vendor = "apple") {
        &[wgpu::Backends::METAL]
    } else {
        &[wgpu::Backends::VULKAN]
    };
    let mut errors = Vec::new();
    for &backends in order {
        let instance = instance_for(backends, dxc);
        let surface = match &window {
            Some(w) => match instance.create_surface(w.clone()) {
                Ok(s) => Some(s),
                Err(e) => {
                    errors.push(format!("{backends:?} surface: {e}"));
                    continue;
                }
            },
            None => None,
        };
        match pollster::block_on(Gpu::with_limits(instance, surface.as_ref(), limits)) {
            Ok(gpu) => return Ok((gpu, surface)),
            Err(e) => errors.push(format!("{backends:?}: {e}")),
        }
    }
    Err(errors.join("; "))
}

/// The swapchain's configuration (bsr-web's: Fifo, 2 frames of latency, opaque: the frame's alpha is the bloom mask).
pub fn surface_config(
    gpu: &Gpu,
    surface: &wgpu::Surface<'_>,
    width: u32,
    height: u32,
) -> Result<wgpu::SurfaceConfiguration, String> {
    let caps = surface.get_capabilities(&gpu.adapter);
    if !caps.formats.contains(&SCENE_FORMAT) {
        return Err(format!(
            "the surface offers no Bgra8Unorm ({:?})",
            caps.formats
        ));
    }
    if !caps.usages.contains(wgpu::TextureUsages::COPY_DST) {
        return Err(format!(
            "the surface's images take no copies ({:?})",
            caps.usages
        ));
    }
    Ok(wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
        format: SCENE_FORMAT,
        width: width.max(1),
        height: height.max(1),
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        alpha_mode: if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes[0]
        },
        view_formats: vec![SCENE_VIEW],
        color_space: wgpu::SurfaceColorSpace::Auto,
    })
}

/// Dual-GPU Macs: MTLCreateSystemDefaultDevice switches to the high-performance GPU and keeps it on while the app holds
/// that device; wgpu's adapter (from MTLCopyAllDevices) switches nothing, so macOS could power the GPU down under the
/// app. Held until the process ends; returns its name and registry id.
#[cfg(target_os = "macos")]
pub fn hold_system_default_device() -> Option<(String, u64)> {
    use objc2_metal::MTLDevice;
    // the system provides a default device to a process linked with Core Graphics
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {}
    let d = objc2_metal::MTLCreateSystemDefaultDevice()?;
    let info = (d.name().to_string(), d.registryID());
    std::mem::forget(d);
    Some(info)
}

/// The Metal device under wgpu's device: its name and registry id.
#[cfg(target_os = "macos")]
pub fn metal_device_of(gpu: &Gpu) -> Option<(String, u64)> {
    use objc2_metal::MTLDevice;
    // SAFETY: the hal device is only read (two properties), on the thread that owns the wgpu device
    let hal = unsafe { gpu.device.as_hal::<wgpu::hal::api::Metal>() }?;
    let d = hal.raw_device();
    Some((d.name().to_string(), d.registryID()))
}

/// The app's Metal device removed, or its removal requested (an eGPU unplugged, the GPU switched off), counts as a lost
/// device.
#[cfg(target_os = "macos")]
pub fn watch_device_removal(registry: u64, lost: std::sync::Arc<std::sync::Mutex<Option<String>>>) {
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_foundation::NSString;
    use objc2_metal::MTLDevice;
    use std::ptr::NonNull;
    let handler = block2::RcBlock::new(
        move |device: NonNull<ProtocolObject<dyn MTLDevice>>, name: NonNull<NSString>| {
            // SAFETY: Metal passes live objects for the call's duration
            let (device, name) = unsafe { (device.as_ref(), name.as_ref()) };
            if device.registryID() != registry {
                return;
            }
            // SAFETY: Metal's constant notification names
            let removed = unsafe {
                name.isEqualToString(objc2_metal::MTLDeviceWasRemovedNotification)
                    || name.isEqualToString(objc2_metal::MTLDeviceRemovalRequestedNotification)
            };
            if removed {
                if let Ok(mut l) = lost.lock() {
                    l.get_or_insert_with(|| format!("Metal: {name} ({})", device.name()));
                }
            }
        },
    );
    let mut observer: *mut ProtocolObject<dyn NSObjectProtocol> = std::ptr::null_mut();
    // SAFETY: an out pointer for the observer; the observer and its handler are kept for the app's lifetime
    let devices = unsafe {
        objc2_metal::MTLCopyAllDevicesWithObserver(
            NonNull::from(&mut observer),
            block2::RcBlock::as_ptr(&handler),
        )
    };
    drop(devices);
    std::mem::forget(handler);
}

/// VSync on: Fifo (every surface has it); off: Mailbox where offered (no tearing), else Immediate (may tear), else Fifo.
pub fn present_mode(offered: &[wgpu::PresentMode], vsync: bool) -> wgpu::PresentMode {
    use wgpu::PresentMode as P;
    if vsync {
        return P::Fifo;
    }
    [P::Mailbox, P::Immediate]
        .into_iter()
        .find(|m| offered.contains(m))
        .unwrap_or(P::Fifo)
}

#[cfg(test)]
mod vsync_tests {
    use wgpu::PresentMode as P;

    /// The offers as DX12, NVIDIA's X11 driver and Metal report them.
    #[test]
    fn present_modes_for_vsync() {
        let dx12 = [P::Mailbox, P::Fifo, P::Immediate];
        let nvidia_x11 = [P::Fifo, P::FifoRelaxed, P::Immediate];
        let metal = [P::Fifo, P::Immediate];
        for offered in [&dx12[..], &nvidia_x11[..], &metal[..], &[P::Fifo][..]] {
            assert_eq!(super::present_mode(offered, true), P::Fifo);
        }
        assert_eq!(super::present_mode(&dx12, false), P::Mailbox);
        assert_eq!(super::present_mode(&nvidia_x11, false), P::Immediate);
        assert_eq!(super::present_mode(&metal, false), P::Immediate);
        assert_eq!(super::present_mode(&[P::Fifo], false), P::Fifo);
        assert!(super::present_text(&metal, wgpu::Backend::Metal).contains("may tear"));
    }
}

/// The Graphics tab's line under VSync: what Off gives on this surface.
pub fn present_text(offered: &[wgpu::PresentMode], _backend: wgpu::Backend) -> String {
    match present_mode(offered, false) {
        wgpu::PresentMode::Mailbox => "Off here: up to twice the refresh rate, no tearing.",
        wgpu::PresentMode::Immediate => "Off here: up to twice the refresh rate; it may tear.",
        _ => "Off isn't available on this display.",
    }
    .to_owned()
}

/// The app's scene texture (the engine's frame).
pub struct Scene {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub width: u32,
    pub height: u32,
}

impl Scene {
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Scene {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("app scene"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[SCENE_VIEW],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(SCENE_VIEW),
            ..Default::default()
        });
        Scene {
            texture,
            view,
            width: width.max(1),
            height: height.max(1),
        }
    }

    /// Into a swapchain image: the bytes as they are at the same size, else scaled with linear filtering on the encoded
    /// bytes (as a browser scales the page's canvas).
    pub fn copy_to(&self, gpu: &Gpu, target: &wgpu::Texture) {
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("scene -> swapchain"),
            });
        if self.width == target.width() && self.height == target.height() {
            let size = wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            };
            enc.copy_texture_to_texture(self.texture.as_image_copy(), target.as_image_copy(), size);
        } else {
            let blit = BLIT.get_or_init(|| Blit::new(&gpu.device));
            let src = self.texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(SCENE_FORMAT),
                ..Default::default()
            });
            let dst = target.create_view(&wgpu::TextureViewDescriptor {
                format: Some(SCENE_FORMAT),
                ..Default::default()
            });
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("scene blit"),
                layout: &blit.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&blit.sampler),
                    },
                ],
            });
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dst,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&blit.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit(Some(enc.finish()));
    }

    /// The scene read back as tight RGBA rows (the alpha as it is: the bloom mask).
    pub fn read_rgba(&self, gpu: &Gpu) -> Vec<u8> {
        read_bgra_texture(gpu, &self.texture)
    }
}

/// The scaled copy's pipeline (one per process: the app has one device).
struct Blit {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

static BLIT: std::sync::OnceLock<Blit> = std::sync::OnceLock::new();

const BLIT_WGSL: &str = "
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear: sampler;
struct V { @builtin(position) p: vec4f, @location(0) uv: vec2f };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: V;
    o.p = vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}
@fragment fn fs(v: V) -> @location(0) vec4f { return textureSample(scene, linear, v.uv); }
";

impl Blit {
    fn new(device: &wgpu::Device) -> Blit {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene blit"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene blit"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SCENE_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("scene blit"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Blit {
            pipeline,
            layout,
            sampler,
        }
    }
}

/// A BGRA8 texture (the scene, a swapchain image with COPY_SRC) read back as tight RGBA rows.
pub fn read_bgra_texture(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<u8> {
    let (w, h) = (texture.width(), texture.height());
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    gpu.queue.submit(Some(enc.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map the readback"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let line = &data[(y * row) as usize..(y * row + w * 4) as usize];
        // BGRA -> RGBA
        for px in line.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    out
}
