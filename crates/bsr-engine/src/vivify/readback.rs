/// wgpu's web map_async callback never came back in the page: the browser maps through a page
/// script.
pub(super) struct Readback {
    pub(super) buf: wgpu::Buffer,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) done: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl Readback {
    pub(super) fn start(buf: wgpu::Buffer) -> Readback {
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
    pub(super) fn poll(&self) -> Option<Option<Vec<u32>>> {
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

#[cfg(target_arch = "wasm32")]
mod web_read {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
export function bsr_read_start(buf) {
    buf.__bsrRead = {state: 0, words: null};
    const r = buf.__bsrRead;
    buf.mapAsync(GPUMapMode.READ).then(
        () => {
            r.words = new Uint32Array(buf.getMappedRange().slice(0));
            buf.unmap();
            r.state = 1;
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

pub(super) fn half_le(b: [u8; 2]) -> f32 {
    let hv = u16::from_le_bytes(b) as u32;
    let (sign, exp, man) = ((hv >> 15) & 1, (hv >> 10) & 31, hv & 1023);
    let mag = match exp {
        0 => man as f32 * (1.0 / 16_777_216.0),
        31 => {
            if man == 0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        e => f32::from_bits(((e + 112) << 23) | (man << 13)),
    };
    if sign == 1 {
        -mag
    } else {
        mag
    }
}

pub(super) fn read_texels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    w: u32,
    h: u32,
) -> Option<Vec<[f32; 4]>> {
    let fmt = tex.format();
    let bpp = match fmt {
        wgpu::TextureFormat::Rgba16Float => 8,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => 4,
        wgpu::TextureFormat::R16Float => 2,
        _ => return None,
    };
    let row = (w * bpp).div_ceil(256) * 256;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rt texels"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(enc.finish()));
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf.slice(..).get_mapped_range().ok()?.to_vec();
    let srgb = fmt == wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let b = (row * y + x * bpp) as usize;
            out.push(match bpp {
                8 => std::array::from_fn(|c| half_le([data[b + c * 2], data[b + c * 2 + 1]])),
                2 => [half_le([data[b], data[b + 1]]), 0.0, 0.0, 1.0],
                _ => std::array::from_fn(|c| {
                    let v = data[b + c] as f32 / 255.0;
                    if srgb && c < 3 {
                        crate::env::gamma_to_linear(v)
                    } else {
                        v
                    }
                }),
            });
        }
    }
    Some(out)
}
