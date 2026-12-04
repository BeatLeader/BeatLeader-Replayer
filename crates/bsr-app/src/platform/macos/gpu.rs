use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use block2::RcBlock;
use bsr_engine::gpu::Gpu;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::NSString;
use objc2_metal::MTLDevice;

/// A Metal device's name and registry id.
type DeviceId = (String, u64);

/// Dual-GPU Macs: MTLCreateSystemDefaultDevice switches to the high-performance GPU and keeps it powered while the app
/// holds that device; wgpu's adapter (from MTLCopyAllDevices) switches nothing, so macOS could power the GPU down
/// under the app.
pub(crate) struct SystemGpu {
    default_device: Option<DeviceId>,
}

impl SystemGpu {
    /// Before wgpu opens its adapter; held until the process ends.
    pub(crate) fn hold() -> SystemGpu {
        // the system provides a default device to a process linked with Core Graphics
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {}
        let default_device = objc2_metal::MTLCreateSystemDefaultDevice().map(|device| {
            let id = (device.name().to_string(), device.registryID());
            std::mem::forget(device);
            id
        });
        SystemGpu { default_device }
    }

    pub(crate) fn offscreen_opened(&self, gpu: &Gpu) {
        self.log_device(&wgpu_device(gpu));
    }

    /// The device's removal (an eGPU unplugged, the GPU switched off) counts as a lost device.
    pub(crate) fn window_opened(&self, gpu: &Gpu, lost: &Arc<Mutex<Option<String>>>) {
        let ours = wgpu_device(gpu);
        if !self.log_device(&ours) {
            eprintln!(
                "gpu: wgpu's Metal device is not the system's default one ({:?} vs {ours:?})",
                self.default_device
            );
        }
        if let Some((_, registry)) = ours {
            watch_device_removal(registry, lost.clone());
        }
    }

    /// Whether wgpu's device is the system's default one.
    fn log_device(&self, ours: &Option<DeviceId>) -> bool {
        let same = matches!((&self.default_device, ours), (Some(d), Some(o)) if d.1 == o.1);
        let json = |device: &Option<DeviceId>| {
            device
                .as_ref()
                .map(|d| serde_json::json!({"name": d.0, "registryID": d.1}))
        };
        println!(
            "{}",
            serde_json::json!({"event": "gpuDevice", "systemDefault": json(&self.default_device), "wgpu": json(ours), "same": same})
        );
        same
    }
}

fn wgpu_device(gpu: &Gpu) -> Option<DeviceId> {
    // SAFETY: the hal device is only read (two properties), on the thread that owns the wgpu device
    let hal = unsafe { gpu.device.as_hal::<wgpu::hal::api::Metal>() }?;
    let device = hal.raw_device();
    Some((device.name().to_string(), device.registryID()))
}

fn watch_device_removal(registry: u64, lost: Arc<Mutex<Option<String>>>) {
    let handler = RcBlock::new(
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
                if let Ok(mut lost) = lost.lock() {
                    lost.get_or_insert_with(|| format!("Metal: {name} ({})", device.name()));
                }
            }
        },
    );
    let mut observer: *mut ProtocolObject<dyn NSObjectProtocol> = std::ptr::null_mut();
    // SAFETY: an out pointer for the observer; the observer and its handler are kept for the app's lifetime
    let devices = unsafe {
        objc2_metal::MTLCopyAllDevicesWithObserver(
            NonNull::from(&mut observer),
            RcBlock::as_ptr(&handler),
        )
    };
    drop(devices);
    std::mem::forget(handler);
}
