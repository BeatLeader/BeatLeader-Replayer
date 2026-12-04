use mach2::kern_return::KERN_SUCCESS;
use mach2::message::mach_msg_type_number_t;
use mach2::task::task_info;
use mach2::task_info::{task_vm_info, TASK_VM_INFO};
use mach2::traps::mach_task_self;
use mach2::vm_types::natural_t;
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_foundation::NSNotificationCenter;
use objc2_ui_kit::{UIApplication, UIApplicationDidReceiveMemoryWarningNotification};

fn megabytes(bytes: f64) -> f64 {
    (bytes / 1048576.0 * 10.0).round() / 10.0
}

/// phys_footprint is what jetsam measures against the memory limit.
pub(crate) fn memory_footprint_mb() -> Option<f64> {
    // SAFETY: the task's own port; a zeroed plain-data struct, its size in natural_t units as the count
    unsafe {
        let mut info: task_vm_info = std::mem::zeroed();
        let mut count = (std::mem::size_of::<task_vm_info>() / std::mem::size_of::<natural_t>())
            as mach_msg_type_number_t;
        let result = task_info(
            mach_task_self(),
            TASK_VM_INFO,
            (&mut info as *mut task_vm_info).cast(),
            &mut count,
        );
        (result == KERN_SUCCESS).then(|| megabytes(info.phys_footprint as f64))
    }
}

/// os_proc_available_memory: how much more the app may use before the system ends it (0 where no limit applies, as on
/// the simulators).
pub(crate) fn available_memory_mb() -> Option<f64> {
    extern "C" {
        fn os_proc_available_memory() -> usize;
    }
    // SAFETY: a plain query of the process' limit
    let bytes = unsafe { os_proc_available_memory() };
    Some(megabytes(bytes as f64))
}

/// winit turns UIKit's memory warning into MemoryWarning.
pub(crate) fn post_memory_warning() {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let application = UIApplication::sharedApplication(main_thread);
    let object: &AnyObject = &application;
    // SAFETY: UIKit's constant name, the application as its object, on the main thread
    unsafe {
        NSNotificationCenter::defaultCenter().postNotificationName_object(
            UIApplicationDidReceiveMemoryWarningNotification,
            Some(object),
        )
    };
}

pub(crate) fn add_loop_event_fields(
    event: &mut serde_json::Value,
    redraw_events: u64,
    pumped: u64,
    inactive: bool,
) {
    event["redrawEvents"] = redraw_events.into();
    event["pumped"] = pumped.into();
    event["footprintMB"] = memory_footprint_mb().into();
    event["availableMB"] = available_memory_mb().into();
    event["inactive"] = inactive.into();
}
