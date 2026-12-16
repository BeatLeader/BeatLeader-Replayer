const PENDING: u32 = 0;
const DONE: u32 = 1;
#[cfg(not(target_arch = "wasm32"))]
const FAILED: u32 = 2;

pub(crate) enum ReadState {
    Pending,
    Failed,
    Done(Vec<u32>),
}

/// wgpu's web map_async callback never came back in the page: the browser maps through a page
/// script.
pub(crate) struct Readback {
    pub(crate) buffer: wgpu::Buffer,
    #[cfg(not(target_arch = "wasm32"))]
    done: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl Readback {
    pub(crate) fn start(buffer: wgpu::Buffer) -> Readback {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let done = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(PENDING));
            let flag = done.clone();
            buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                flag.store(
                    if r.is_ok() { DONE } else { FAILED },
                    std::sync::atomic::Ordering::Release,
                )
            });
            Readback { buffer, done }
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(b) = buffer.as_webgpu() {
                web_read::bsr_read_start(b.as_ref());
            }
            Readback { buffer }
        }
    }

    pub(crate) fn poll(&self) -> ReadState {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match self.done.load(std::sync::atomic::Ordering::Acquire) {
                PENDING => ReadState::Pending,
                DONE => {
                    let words = self
                        .buffer
                        .slice(..)
                        .get_mapped_range()
                        .ok()
                        .map(|v| bytemuck::cast_slice::<u8, u32>(&v).to_vec());
                    self.buffer.unmap();
                    words.map_or(ReadState::Failed, ReadState::Done)
                }
                _ => ReadState::Failed,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let Some(b) = self.buffer.as_webgpu() else {
                return ReadState::Pending;
            };
            match web_read::bsr_read_state(b.as_ref()) {
                PENDING => ReadState::Pending,
                DONE => ReadState::Done(
                    (0..(self.buffer.size() / 4) as u32)
                        .map(|i| web_read::bsr_read_word(b.as_ref(), i))
                        .collect(),
                ),
                _ => ReadState::Failed,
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
