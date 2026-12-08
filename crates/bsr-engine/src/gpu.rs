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
                // Depth24PlusStencil8), BC blocks (else RGBA8), filterable f32 (else f16), RG11B10
                // like the game's bloom targets (else f16).
                required_features: adapter.features()
                    & (wgpu::Features::DEPTH32FLOAT_STENCIL8
                        | wgpu::Features::TEXTURE_COMPRESSION_BC
                        | wgpu::Features::FLOAT32_FILTERABLE
                        | wgpu::Features::RG11B10UFLOAT_RENDERABLE),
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
