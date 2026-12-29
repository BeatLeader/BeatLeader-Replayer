//! The device, the window's surface and the app's scene texture. Vulkan first on Windows (falling back to D3D12 when
//! no Vulkan adapter takes the surface), Vulkan on Linux, Metal on Apple. The engine renders into the scene texture
//! (Bgra8Unorm drawn through a Bgra8UnormSrgb view: what Chrome gives the page on Windows), copied byte for byte into
//! the swapchain; it keeps the last frame while the engine holds, as the page's canvas does.

mod blit;
mod readback;
mod scene;
mod surface;

use std::sync::Arc;

use bsr_engine::gpu::{Gpu, LimitsChoice};

pub(crate) use self::readback::read_bgra_texture;
pub(crate) use self::scene::Scene;
pub(crate) use self::surface::{frame_latency, present_mode, present_text, surface_config};

/// The engine's frame format (the view it renders through).
pub(crate) const SCENE_VIEW: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
/// The scene texture's own format (its bytes copy 1:1 into a Bgra8Unorm swapchain).
pub(crate) const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

const DXC_LIBRARY: &str = "dxcompiler.dll";

/// The shader compiler's DLL: `--dxc <path>`, else a dxcompiler.dll beside the exe (DXC by default when it ships with
/// the app), unless `--fxc`; None: FXC (wgpu's own, no DLL).
pub(crate) fn dxc_path(given: Option<&str>, fxc: bool) -> Option<String> {
    if fxc {
        return None;
    }
    if let Some(path) = given {
        return Some(path.to_owned());
    }
    let beside = std::env::current_exe().ok()?.with_file_name(DXC_LIBRARY);
    beside.is_file().then(|| beside.display().to_string())
}

/// D3D12's shader compiler: FXC unless `dxc` names a dxcompiler.dll.
fn instance_for(backends: wgpu::Backends, dxc: Option<&str>) -> wgpu::Instance {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    descriptor.backend_options.dx12.shader_compiler = match dxc {
        Some(path) => wgpu::Dx12Compiler::DynamicDxc {
            dxc_path: path.to_owned(),
        },
        None => wgpu::Dx12Compiler::Fxc,
    };
    wgpu::Instance::new(descriptor)
}

/// `window` None: offscreen.
pub(crate) fn open(
    window: Option<Arc<winit::window::Window>>,
    limits: LimitsChoice,
    vulkan_only: bool,
    dxc: Option<&str>,
) -> Result<(Gpu, Option<wgpu::Surface<'static>>), String> {
    let order: &[wgpu::Backends] = if vulkan_only {
        &[wgpu::Backends::VULKAN]
    } else {
        crate::platform::GPU_BACKENDS
    };
    let mut errors = Vec::new();
    for &backends in order {
        let instance = instance_for(backends, dxc);
        let surface = match &window {
            Some(window) => match instance.create_surface(window.clone()) {
                Ok(surface) => Some(surface),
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
