/// wgpu's web map_async callback never came back in the page: the browser maps through a page
/// script.
pub(crate) struct Readback {
    pub(crate) buf: wgpu::Buffer,
    #[cfg(not(target_arch = "wasm32"))]
    done: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl Readback {
    pub(crate) fn start(buf: wgpu::Buffer) -> Readback {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let done = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
            let flag = done.clone();
            buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                flag.store(
                    if r.is_ok() { 1 } else { 2 },
                    std::sync::atomic::Ordering::Release,
                )
            });
            Readback { buf, done }
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(b) = buf.as_webgpu() {
                web_read::bsr_read_start(b.as_ref());
            }
            Readback { buf }
        }
    }

    /// None: still on its way; Some(None): failed; Some(Some(words)).
    pub(crate) fn poll(&self) -> Option<Option<Vec<u32>>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match self.done.load(std::sync::atomic::Ordering::Acquire) {
                0 => None,
                1 => {
                    let words = self
                        .buf
                        .slice(..)
                        .get_mapped_range()
                        .ok()
                        .map(|v| bytemuck::cast_slice::<u8, u32>(&v).to_vec());
                    self.buf.unmap();
                    Some(words)
                }
                _ => Some(None),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let b = self.buf.as_webgpu()?;
            match web_read::bsr_read_state(b.as_ref()) {
                0 => None,
                1 => Some(Some(
                    (0..(self.buf.size() / 4) as u32)
                        .map(|i| web_read::bsr_read_word(b.as_ref(), i))
                        .collect(),
                )),
                _ => Some(None),
            }
        }
    }
}

/// WebKit's GPU process hands an empty range to a mapping it can't back (memory pressure): a short
/// range fails the read.
#[cfg(target_arch = "wasm32")]
mod web_read {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
export function bsr_read_start(buf) {
    buf.__bsrRead = {state: 0, words: null};
    const r = buf.__bsrRead;
    buf.mapAsync(GPUMapMode.READ).then(
        () => {
            try {
                const range = buf.getMappedRange();
                if (range.byteLength >= buf.size) {
                    r.words = new Uint32Array(range.slice(0, buf.size));
                    r.state = 1;
                } else {
                    r.state = 2;
                }
            } catch (_) {
                r.state = 2;
            } finally {
                buf.unmap();
            }
        },
        () => {
            r.state = 2;
        });
}
export function bsr_read_state(buf) {
    return buf.__bsrRead ? buf.__bsrRead.state : 2;
}
export function bsr_read_word(buf, i) {
    const r = buf.__bsrRead;
    return r && r.words && i < r.words.length ? r.words[i] : 0;
}
"#)]
    extern "C" {
        pub fn bsr_read_start(buf: &JsValue);
        pub fn bsr_read_state(buf: &JsValue) -> u32;
        pub fn bsr_read_word(buf: &JsValue, i: u32) -> u32;
    }
}
