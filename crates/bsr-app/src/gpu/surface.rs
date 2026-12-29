use bsr_engine::gpu::Gpu;

use super::{SCENE_FORMAT, SCENE_VIEW};

/// The swapchain's configuration (bsr-web's: Fifo, 2 frames of latency, opaque: the frame's alpha is the bloom mask).
pub(crate) fn surface_config(
    gpu: &Gpu,
    surface: &wgpu::Surface<'_>,
    width: u32,
    height: u32,
) -> Result<wgpu::SurfaceConfiguration, String> {
    let capabilities = surface.get_capabilities(&gpu.adapter);
    if !capabilities.formats.contains(&SCENE_FORMAT) {
        return Err(format!(
            "the surface offers no Bgra8Unorm ({:?})",
            capabilities.formats
        ));
    }
    // On Metal, omitting COPY_DST lets wgpu set CAMetalLayer.framebufferOnly = true
    // (enabling Apple Silicon's lossless framebuffer compression; Scene::encode_copy_to uses its blit pass).
    let use_copy_dst = gpu.adapter.get_info().backend != wgpu::Backend::Metal
        && capabilities.usages.contains(wgpu::TextureUsages::COPY_DST);
    let usage = if use_copy_dst {
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST
    } else {
        wgpu::TextureUsages::RENDER_ATTACHMENT
    };
    Ok(wgpu::SurfaceConfiguration {
        usage,
        format: SCENE_FORMAT,
        width: width.max(1),
        height: height.max(1),
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        alpha_mode: if capabilities
            .alpha_modes
            .contains(&wgpu::CompositeAlphaMode::Opaque)
        {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            capabilities.alpha_modes[0]
        },
        view_formats: vec![SCENE_VIEW],
        color_space: wgpu::SurfaceColorSpace::Auto,
    })
}

/// VSync on: Fifo (every surface has it); off: Immediate where offered (no cap, may tear), else Mailbox (no tearing;
/// D3D12 draws at most twice the refresh rate), else Fifo.
pub(crate) fn present_mode(offered: &[wgpu::PresentMode], vsync: bool) -> wgpu::PresentMode {
    use wgpu::PresentMode as P;
    if vsync {
        return P::Fifo;
    }
    [P::Immediate, P::Mailbox]
        .into_iter()
        .find(|m| offered.contains(m))
        .unwrap_or(P::Fifo)
}

/// Swapchain frames in flight: 2 with VSync (low latency), 4 without so a fast GPU isn't starved by the swapchain's
/// waitable object on D3D12.
pub(crate) fn frame_latency(mode: wgpu::PresentMode) -> u32 {
    match mode {
        wgpu::PresentMode::Immediate | wgpu::PresentMode::Mailbox => 4,
        _ => 2,
    }
}

/// The Graphics tab's line under VSync: what Off gives on this surface.
pub(crate) fn present_text(offered: &[wgpu::PresentMode]) -> String {
    match present_mode(offered, false) {
        wgpu::PresentMode::Mailbox => "Off here: above the refresh rate where the system allows it, no tearing.",
        wgpu::PresentMode::Immediate => "Off here: as many frames as the GPU can draw; it may tear. The frame rate limit still applies.",
        _ => "Off isn't available on this display.",
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use wgpu::PresentMode as P;

    use super::{frame_latency, present_mode, present_text};

    /// The offers as DX12, NVIDIA's X11 driver and Metal report them.
    #[test]
    fn present_modes_for_vsync() {
        let dx12 = [P::Mailbox, P::Fifo, P::Immediate];
        let nvidia_x11 = [P::Fifo, P::FifoRelaxed, P::Immediate];
        let metal = [P::Fifo, P::Immediate];
        for offered in [&dx12[..], &nvidia_x11[..], &metal[..], &[P::Fifo][..]] {
            assert_eq!(present_mode(offered, true), P::Fifo);
        }
        assert_eq!(present_mode(&dx12, false), P::Immediate);
        assert_eq!(present_mode(&[P::Mailbox, P::Fifo], false), P::Mailbox);
        assert_eq!(present_mode(&nvidia_x11, false), P::Immediate);
        assert_eq!(present_mode(&metal, false), P::Immediate);
        assert_eq!(present_mode(&[P::Fifo], false), P::Fifo);
        assert!(present_text(&metal).contains("may tear"));
        assert_eq!(frame_latency(P::Fifo), 2);
        assert_eq!(frame_latency(P::Immediate), 4);
        assert_eq!(frame_latency(P::Mailbox), 4);
    }
}
