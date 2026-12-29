//! The VP9 keyframe header's colour config, which a VP9 decoder's configuration needs.

#![allow(dead_code)]

const FRAME_MARKER: u32 = 2;
const SYNC_CODE: [u32; 3] = [0x49, 0x83, 0x42];
const COLOR_SPACE_SRGB: u8 = 7;

/// A VP9 keyframe's uncompressed header: what a decoder's VPCodecConfigurationRecord holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct KeyframeHeader {
    pub(crate) profile: u8,
    pub(crate) bit_depth: u8,
    /// 0 unknown, 1 BT.601, 2 BT.709, 3 SMPTE-170, 4 SMPTE-240, 5 BT.2020, 6 reserved, 7 sRGB
    pub(crate) color_space: u8,
    pub(crate) full_range: bool,
    pub(crate) subsampling_x: bool,
    pub(crate) subsampling_y: bool,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// The header of a VP9 frame that is a shown or hidden keyframe (None for an inter frame, a frame showing an
/// existing one, or bytes that are not VP9).
pub(crate) fn keyframe_header(frame: &[u8]) -> Option<KeyframeHeader> {
    let mut bits = BitReader {
        bytes: frame,
        position: 0,
    };
    if bits.read(2)? != FRAME_MARKER {
        return None;
    }
    let profile_low = bits.read(1)?;
    let profile_high = bits.read(1)?;
    let profile = (profile_high << 1 | profile_low) as u8;
    if profile == 3 {
        bits.read(1)?;
    }
    let show_existing_frame = bits.read(1)? == 1;
    if show_existing_frame {
        return None;
    }
    let frame_type = bits.read(1)?;
    let _show_frame = bits.read(1)?;
    let _error_resilient = bits.read(1)?;
    if frame_type != 0 {
        return None;
    }
    for expected in SYNC_CODE {
        if bits.read(8)? != expected {
            return None;
        }
    }
    let bit_depth = if profile >= 2 {
        if bits.read(1)? == 1 {
            12
        } else {
            10
        }
    } else {
        8
    };
    let color_space = bits.read(3)? as u8;
    let (full_range, subsampling_x, subsampling_y) = if color_space != COLOR_SPACE_SRGB {
        let full_range = bits.read(1)? == 1;
        if profile == 1 || profile == 3 {
            let subsampling_x = bits.read(1)? == 1;
            let subsampling_y = bits.read(1)? == 1;
            bits.read(1)?;
            (full_range, subsampling_x, subsampling_y)
        } else {
            (full_range, true, true)
        }
    } else {
        if profile == 1 || profile == 3 {
            bits.read(1)?;
        }
        (true, false, false)
    };
    let width = bits.read(16)? + 1;
    let height = bits.read(16)? + 1;
    Some(KeyframeHeader {
        profile,
        bit_depth,
        color_space,
        full_range,
        subsampling_x,
        subsampling_y,
        width,
        height,
    })
}

/// Most significant bit first.
struct BitReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl BitReader<'_> {
    fn read(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let byte = *self.bytes.get(self.position / 8)?;
            value = (value << 1) | u32::from((byte >> (7 - self.position % 8)) & 1);
            self.position += 1;
        }
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile 0 keyframe header (BT.709, studio range, 1280 x 720) and an inter frame.
    #[test]
    fn reads_a_keyframe_header() {
        // frame marker 10, profile 0 (0, 0), show_existing 0, key 0, show 1, error_res 0 | sync code | cs 2 (010), range
        // 0, width-1 1279, height-1 719
        let mut bits = String::from("10000010");
        bits += "010010011000001101000010";
        bits += "0100";
        bits += &format!("{:016b}{:016b}", 1279, 719);
        while bits.len() % 8 != 0 {
            bits.push('0');
        }
        let bytes: Vec<u8> = bits
            .as_bytes()
            .chunks(8)
            .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 2).unwrap())
            .collect();
        let header = keyframe_header(&bytes).unwrap();
        assert_eq!(
            header,
            KeyframeHeader {
                profile: 0,
                bit_depth: 8,
                color_space: 2,
                full_range: false,
                subsampling_x: true,
                subsampling_y: true,
                width: 1280,
                height: 720
            }
        );
        // an inter frame (frame_type 1)
        assert!(keyframe_header(&[0b1000_0110, 0]).is_none());
    }
}
