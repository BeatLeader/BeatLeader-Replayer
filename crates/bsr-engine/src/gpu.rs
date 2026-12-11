/// GPU-written draw arguments (all but the iOS simulator); without them the environment's particle
/// systems and Vivify's tessellated draws are left out.
pub static INDIRECT_DRAWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[derive(Clone)]
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

#[derive(Debug)]
pub enum GpuError {
    Adapter(String),
    Device(String),
    Surface(String),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::Adapter(e) => write!(f, "no WebGPU adapter: {e}"),
            GpuError::Device(e) => write!(f, "device request failed: {e}"),
            GpuError::Surface(e) => write!(f, "surface creation failed: {e}"),
        }
    }
}

impl std::error::Error for GpuError {}

pub fn instance() -> wgpu::Instance {
    #[cfg(target_arch = "wasm32")]
    let backends = wgpu::Backends::BROWSER_WEBGPU;
    // D3D12 like Chrome's WebGPU on Windows (Dawn)
    #[cfg(all(not(target_arch = "wasm32"), windows))]
    let backends = wgpu::Backends::DX12;
    #[cfg(all(
        not(target_arch = "wasm32"),
        not(windows),
        not(target_vendor = "apple")
    ))]
    let backends = wgpu::Backends::VULKAN;
    #[cfg(target_vendor = "apple")]
    let backends = wgpu::Backends::METAL;
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = backends;
    wgpu::Instance::new(desc)
}

pub fn texel_features(device: &wgpu::Device) -> bsr_pack::TexelFeatures {
    let f = device.features();
    bsr_pack::TexelFeatures {
        bc: f.contains(wgpu::Features::TEXTURE_COMPRESSION_BC),
        astc: f.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC),
        float32_filterable: f.contains(wgpu::Features::FLOAT32_FILTERABLE),
    }
}

thread_local! { static STAGED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }

/// Counts bytes passed to `Queue::write_texture` / `write_buffer`; every 16 MiB an empty submit.
/// Queue writes stay staged until the next submit (WebKit: in the GPU process's own memory), and a
/// load writes hundreds of MB in one task without a frame: on an iPad, Safari's GPU process then
/// outgrew its 300 MB jetsam limit and the device was lost.
pub fn staged(queue: &wgpu::Queue, bytes: usize) {
    let total = STAGED.get() + bytes as u64;
    if total < 16 << 20 {
        STAGED.set(total);
        return;
    }
    STAGED.set(0);
    queue.submit(std::iter::empty());
}

/// `wgpu::util::DeviceExt::create_buffer_init` through the queue: WebKit's GPU process hands an empty range to a
/// buffer mapped at creation when it can't back it (memory pressure).
pub fn create_buffer_init(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    desc: &wgpu::util::BufferInitDescriptor<'_>,
) -> wgpu::Buffer {
    let size = (desc.contents.len() as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: desc.label,
        size,
        usage: desc.usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if size == desc.contents.len() as u64 {
        queue.write_buffer(&buffer, 0, desc.contents);
    } else {
        let mut padded = desc.contents.to_vec();
        padded.resize(size as usize, 0);
        queue.write_buffer(&buffer, 0, &padded);
    }
    staged(queue, size as usize);
    buffer
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LimitsChoice {
    #[default]
    Adapter,
    /// The WebGPU spec's guaranteed floor: a test switch.
    SpecDefault,
}

impl LimitsChoice {
    pub fn limits(self, adapter: &wgpu::Adapter) -> wgpu::Limits {
        match self {
            LimitsChoice::Adapter => adapter.limits(),
            LimitsChoice::SpecDefault => wgpu::Limits::default(),
        }
    }
}

impl Gpu {
    pub async fn new(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Gpu, GpuError> {
        Gpu::with_limits(instance, surface, LimitsChoice::Adapter).await
    }

    pub async fn with_limits(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        limits: LimitsChoice,
    ) -> Result<Gpu, GpuError> {
        Gpu::with_features(instance, surface, limits, wgpu::Features::empty()).await
    }

    /// `without`: optional features left out even where the adapter has them (a test switch for
    /// the fallbacks).
    pub async fn with_features(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        limits: LimitsChoice,
        without: wgpu::Features,
    ) -> Result<Gpu, GpuError> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface,
                ..Default::default()
            })
            .await
            .map_err(|e| GpuError::Adapter(e.to_string()))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("bsr device"),
                // Optional, each with a fallback: D32 depth like the game's D3D11 target (else
                // Depth24PlusStencil8), BC blocks (else RGBA8, or the packs' ASTC builds), filterable
                // f32 (else f16), RG11B10 like the game's bloom targets (else f16).
                required_features: adapter.features()
                    & (wgpu::Features::DEPTH32FLOAT_STENCIL8
                        | wgpu::Features::TEXTURE_COMPRESSION_BC
                        | wgpu::Features::TEXTURE_COMPRESSION_ASTC
                        | wgpu::Features::FLOAT32_FILTERABLE
                        | wgpu::Features::RG11B10UFLOAT_RENDERABLE)
                        - without,
                required_limits: limits.limits(&adapter),
                ..Default::default()
            })
            .await
            .map_err(|e| GpuError::Device(e.to_string()))?;
        INDIRECT_DRAWS.store(
            adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION),
            std::sync::atomic::Ordering::Relaxed,
        );
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
        })
    }
}
