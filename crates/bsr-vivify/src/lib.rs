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
    bsr_format::zip::crc32_update(0, data)
}
