pub trait ExtBridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String>;
    /// None: `call`'s bytes.
    fn call_in_place(&mut self, _message: &[u8]) -> Option<Result<Box<dyn AnswerBytes>, String>> {
        None
    }
}

pub trait AnswerBytes {
    fn len(&self) -> usize;
    fn read(&self, at: usize, out: &mut [u8]);
    /// None: the data has to be copied out.
    fn write_texture(
        &self,
        _queue: &wgpu::Queue,
        _texture: &wgpu::Texture,
        _write: &TextureWrite,
    ) -> Option<Result<(), String>> {
        None
    }
}

/// The data is the answer's `len` bytes from `at`.
pub struct TextureWrite {
    pub mip: u32,
    pub origin: [u32; 3],
    pub size: [u32; 3],
    pub bytes_per_row: u32,
    pub at: usize,
    pub len: usize,
}

/// The page's wasm ABI (`bsr_ext_alloc`, `bsr_ext_call`, `bsr_ext_free`).
#[cfg(not(target_arch = "wasm32"))]
pub struct LibraryBridge {
    pub(super) alloc: unsafe extern "C" fn(usize) -> *mut u8,
    pub(super) call: unsafe extern "C" fn(*const u8, usize) -> *mut u8,
    pub(super) free: unsafe extern "C" fn(*mut u8, usize),
    pub(super) _library: libloading::Library,
}

#[cfg(not(target_arch = "wasm32"))]
impl LibraryBridge {
    pub fn open(path: &std::path::Path) -> Result<LibraryBridge, String> {
        // SAFETY: loading runs the library's initializers, and its exports are taken with the ABI's
        // signatures
        unsafe {
            let library = libloading::Library::new(path).map_err(|e| e.to_string())?;
            let alloc = *library
                .get::<unsafe extern "C" fn(usize) -> *mut u8>(b"bsr_ext_alloc")
                .map_err(|e| e.to_string())?;
            let call = *library
                .get::<unsafe extern "C" fn(*const u8, usize) -> *mut u8>(b"bsr_ext_call")
                .map_err(|e| e.to_string())?;
            let free = *library
                .get::<unsafe extern "C" fn(*mut u8, usize)>(b"bsr_ext_free")
                .map_err(|e| e.to_string())?;
            Ok(LibraryBridge {
                alloc,
                call,
                free,
                _library: library,
            })
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ExtBridge for LibraryBridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        // SAFETY: the buffers are the module's own, used within the lengths the ABI gives them
        unsafe {
            let buf = (self.alloc)(message.len());
            if buf.is_null() {
                return Err("the module couldn't allocate the message".into());
            }
            std::ptr::copy_nonoverlapping(message.as_ptr(), buf, message.len());
            let answer = (self.call)(buf, message.len());
            (self.free)(buf, message.len());
            if answer.is_null() {
                return Err("the module failed".into());
            }
            let len = u32::from_le_bytes(std::slice::from_raw_parts(answer, 4).try_into().unwrap())
                as usize;
            let out = std::slice::from_raw_parts(answer.add(4), len).to_vec();
            (self.free)(answer, 4 + len);
            Ok(out)
        }
    }
}
