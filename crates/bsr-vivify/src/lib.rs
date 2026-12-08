#[cfg(feature = "convert")]
pub mod assets;
#[cfg(feature = "convert")]
pub mod convert;
#[cfg(feature = "convert")]
pub mod custom;
pub mod pack;
pub mod runtime;
pub mod shader;
#[cfg(feature = "convert")]
pub mod unity;

#[cfg(feature = "convert")]
pub use unity::{class, keep_drawable, keep_serialized, AssetBundle, Error, ObjRef, Value};

/// Unity's bundle CRC, Animator.StringToHash and binding path hashes.
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        table[i as usize] = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}
