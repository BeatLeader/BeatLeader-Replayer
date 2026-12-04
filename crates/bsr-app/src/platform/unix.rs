use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::Arc;

pub(crate) fn process_cpu_seconds() -> Option<f64> {
    // SAFETY: an out struct for the call
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: as above
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return None;
    }
    let seconds = |v: libc::timeval| v.tv_sec as f64 + v.tv_usec as f64 / 1e6;
    Some(seconds(usage.ru_utime) + seconds(usage.ru_stime))
}

/// A read-only file mapping: a 55 MB CJK font costs only the pages its glyphs touch.
struct Mapped {
    start: *const u8,
    len: usize,
}

// SAFETY: a read-only mapping, never written; unmapped once, on drop
unsafe impl Send for Mapped {}
// SAFETY: as above
unsafe impl Sync for Mapped {}

impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: the mapping holds `len` readable bytes until drop
        unsafe { std::slice::from_raw_parts(self.start, self.len) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: the mapping made in map_file, with its length
        unsafe {
            libc::munmap(self.start as *mut libc::c_void, self.len);
        }
    }
}

pub(super) fn map_file(path: &Path) -> Option<Arc<dyn AsRef<[u8]> + Send + Sync>> {
    let file = std::fs::File::open(path).ok()?;
    let len = usize::try_from(file.metadata().ok()?.len())
        .ok()
        .filter(|&l| l > 0)?;
    // SAFETY: a private read-only mapping of the whole open file; it stays valid after the descriptor closes
    let start = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        )
    };
    if start == libc::MAP_FAILED {
        return None;
    }
    Some(Arc::new(Mapped {
        start: start as *const u8,
        len,
    }))
}
