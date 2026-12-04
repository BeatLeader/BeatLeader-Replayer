use std::ffi::CStr;

use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_port::mach_port_deallocate;
use mach2::mach_types::{thread_act_array_t, thread_act_t};
use mach2::message::mach_msg_type_number_t;
use mach2::task::task_threads;
use mach2::traps::mach_task_self;
use mach2::vm::mach_vm_deallocate;

use crate::platform::threads::{group_threads, ThreadGroup};

pub(crate) use crate::platform::unix::process_cpu_seconds;

/// THREAD_EXTENDED_INFO has the pthread's name.
pub(crate) fn thread_cpu() -> Vec<ThreadGroup> {
    let mut threads = Vec::new();
    // SAFETY: the task's thread list (a vm allocation of `count` ports, freed below with each port right), each
    // thread's extended info into a zeroed struct of the count's size
    unsafe {
        let task = mach_task_self();
        let mut list: thread_act_array_t = std::ptr::null_mut();
        let mut count: mach_msg_type_number_t = 0;
        if task_threads(task, &mut list, &mut count) != KERN_SUCCESS || list.is_null() {
            return Vec::new();
        }
        for i in 0..count as usize {
            let thread = *list.add(i);
            let mut info: libc::thread_extended_info = std::mem::zeroed();
            let mut info_count = libc::THREAD_EXTENDED_INFO_COUNT;
            if libc::thread_info(
                thread,
                libc::THREAD_EXTENDED_INFO as libc::thread_flavor_t,
                (&mut info as *mut libc::thread_extended_info).cast(),
                &mut info_count,
            ) == KERN_SUCCESS
            {
                let ms = (info.pth_user_time + info.pth_system_time) as f64 / 1e6;
                let name = CStr::from_ptr(info.pth_name.as_ptr())
                    .to_string_lossy()
                    .into_owned();
                threads.push((name, ms));
            }
            mach_port_deallocate(task, thread);
        }
        mach_vm_deallocate(
            task,
            list as u64,
            (count as usize * std::mem::size_of::<thread_act_t>()) as u64,
        );
    }
    group_threads(threads)
}
