//! BC1 / BC3 / BC4 / BC5 / BC7 blocks decoded to RGBA8 (for devices without `texture-compression-bc`), with the
//! D3D11 functional spec's arithmetic:
//! - BC1-BC5: UNORM endpoints (v/31, v/63, v/255), exact palette lerps, each value rounded to the nearest 8-bit
//!   level (ties to even, which only the BC1 3-color midpoint can hit). BC3 color blocks are always 4-color.
//! - BC4/BC5 decode as (r, 0, 0, 1) / (r, g, 0, 1), like their WebGPU formats sample.
//! - BC7: the spec's integer decode (bit-exact); reserved mode 8 -> (0, 0, 0, 0).
//!
//! Rows stay in the data's order.

use crate::TexelFormat;

/// None for a format that isn't block-compressed or data shorter than the level.
pub fn decode(format: TexelFormat, data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let (dim, block_bytes) = format.block();
    if dim != 4 {
        return None;
    }
    let block_bytes = block_bytes as usize;
    let (w, h) = (width as usize, height as usize);
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    if data.len() < bw * bh * block_bytes {
        return None;
    }
    let mut out = vec![0u8; w * h * 4];
    for by in 0..bh {
        for bx in 0..bw {
            let at = (by * bw + bx) * block_bytes;
            let block = &data[at..at + block_bytes];
            let texels = decode_block(format, block)?;
            for y in 0..4 {
                for x in 0..4 {
                    let (px, py) = (bx * 4 + x, by * 4 + y);
                    if px < w && py < h {
                        let o = (py * w + px) * 4;
                        out[o..o + 4].copy_from_slice(&texels[y * 4 + x]);
                    }
                }
            }
        }
    }
    Some(out)
}

/// Row-major texels.
pub fn decode_block(format: TexelFormat, block: &[u8]) -> Option<[[u8; 4]; 16]> {
    use TexelFormat::*;
    Some(match format {
        Bc1RgbaUnorm | Bc1RgbaUnormSrgb => bc1_block(block.get(0..8)?, true),
        Bc3RgbaUnorm | Bc3RgbaUnormSrgb => {
            let mut t = bc1_block(block.get(8..16)?, false);
            let a = bc4_values(block.get(0..8)?);
            for i in 0..16 {
                t[i][3] = a[i];
            }
            t
        }
        Bc4RUnorm => {
            let r = bc4_values(block.get(0..8)?);
            std::array::from_fn(|i| [r[i], 0, 0, 255])
        }
        Bc5RgUnorm => {
            let r = bc4_values(block.get(0..8)?);
            let g = bc4_values(block.get(8..16)?);
            std::array::from_fn(|i| [r[i], g[i], 0, 255])
        }
        Bc7RgbaUnorm | Bc7RgbaUnormSrgb => bc7_block(block.get(0..16)?.try_into().unwrap()),
        _ => return None,
    })
}

/// Ties to even.
fn round_div(n: u32, d: u32) -> u8 {
    let (q, r) = (n / d, n % d);
    (if 2 * r > d || (2 * r == d && q & 1 == 1) { q + 1 } else { q }) as u8
}

/// The fields and their maxima.
fn rgb565(c: u16) -> [(u32, u32); 3] {
    [(((c >> 11) & 31) as u32, 31), (((c >> 5) & 63) as u32, 63), ((c & 31) as u32, 31)]
}

/// Also BC3's color block, with `bc1` false (always 4-color).
fn bc1_block(b: &[u8], bc1: bool) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    let (e0, e1) = (rgb565(c0), rgb565(c1));
    let mut pal = [[0u8; 4]; 4];
    for ch in 0..3 {
        let ((a, m), (c, _)) = (e0[ch], e1[ch]);
        pal[0][ch] = round_div(255 * a, m);
        pal[1][ch] = round_div(255 * c, m);
        if !bc1 || c0 > c1 {
            // color_2 = 2/3 color_0 + 1/3 color_1, color_3 = 1/3 color_0 + 2/3 color_1
            pal[2][ch] = round_div(255 * (2 * a + c), 3 * m);
            pal[3][ch] = round_div(255 * (a + 2 * c), 3 * m);
        } else {
            // color_2 = 1/2 color_0 + 1/2 color_1, color_3 = transparent black
            pal[2][ch] = round_div(255 * (a + c), 2 * m);
        }
    }
    pal[0][3] = 255;
    pal[1][3] = 255;
    pal[2][3] = 255;
    pal[3][3] = if !bc1 || c0 > c1 { 255 } else { 0 };
    let bits = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    std::array::from_fn(|i| pal[((bits >> (2 * i)) & 3) as usize])
}

/// Also BC3's alpha and BC5's channels.
fn bc4_values(b: &[u8]) -> [u8; 16] {
    let (r0, r1) = (b[0] as u32, b[1] as u32);
    let mut pal = [0u8; 8];
    pal[0] = r0 as u8;
    pal[1] = r1 as u8;
    if r0 > r1 {
        // red_2..red_7 = ((8 - i) red_0 + (i - 1) red_1) / 7
        for i in 2..8 {
            pal[i] = round_div((8 - i as u32) * r0 + (i as u32 - 1) * r1, 7);
        }
    } else {
        // red_2..red_5 = ((6 - i) red_0 + (i - 1) red_1) / 5, red_6 = 0, red_7 = 1
        for i in 2..6 {
            pal[i] = round_div((6 - i as u32) * r0 + (i as u32 - 1) * r1, 5);
        }
        pal[6] = 0;
        pal[7] = 255;
    }
    let mut bits = 0u64;
    for k in 0..6 {
        bits |= (b[2 + k] as u64) << (8 * k);
    }
    std::array::from_fn(|i| pal[((bits >> (3 * i)) & 7) as usize])
}

/// BC7 mode table: subsets, partition bits, rotation bits, index-selection bits, color bits, alpha bits, per-endpoint
/// p-bits, shared (per-subset) p-bits, index bits, second index set bits.
const BC7_MODES: [[u32; 10]; 8] = [
    [3, 4, 0, 0, 4, 0, 1, 0, 3, 0],
    [2, 6, 0, 0, 6, 0, 0, 1, 3, 0],
    [3, 6, 0, 0, 5, 0, 0, 0, 2, 0],
    [2, 6, 0, 0, 7, 0, 1, 0, 2, 0],
    [1, 0, 2, 1, 5, 6, 0, 0, 2, 3],
    [1, 0, 2, 0, 7, 8, 0, 0, 2, 2],
    [1, 0, 0, 0, 7, 7, 1, 0, 4, 0],
    [2, 6, 0, 0, 5, 5, 1, 0, 2, 0],
];

const BC7_WEIGHTS2: [u32; 4] = [0, 21, 43, 64];
const BC7_WEIGHTS3: [u32; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
const BC7_WEIGHTS4: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

fn bc7_weight(bits: u32, index: u32) -> u32 {
    match bits {
        2 => BC7_WEIGHTS2[index as usize],
        3 => BC7_WEIGHTS3[index as usize],
        _ => BC7_WEIGHTS4[index as usize],
    }
}

/// 8: the reserved encoding.
pub fn bc7_mode(block: &[u8]) -> u32 {
    block[0].trailing_zeros().min(8)
}

fn bc7_subset(subsets: u32, partition: u32, i: u32) -> u32 {
    match subsets {
        2 => (P2[partition as usize] as u32 >> i) & 1,
        3 => (P3[partition as usize] >> (2 * i)) & 3,
        _ => 0,
    }
}

/// Whether texel `i` is its subset's anchor (its index is stored with one bit less).
fn bc7_anchor(subsets: u32, partition: u32, i: u32) -> bool {
    i == 0
        || match subsets {
            2 => i == A2[partition as usize] as u32,
            3 => i == A3[0][partition as usize] as u32 || i == A3[1][partition as usize] as u32,
            _ => false,
        }
}

fn bc7_block(b: &[u8; 16]) -> [[u8; 4]; 16] {
    let mode = bc7_mode(b);
    if mode >= 8 {
        return [[0; 4]; 16];
    }
    let m = BC7_MODES[mode as usize];
    let (subsets, part_bits, rot_bits, isel_bits, color_bits, alpha_bits, ep_pbits, shared_pbits, idx_bits, idx2_bits) =
        (m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8], m[9]);
    let bits = u128::from_le_bytes(*b);
    let mut pos = mode + 1;
    let mut read = |n: u32| -> u32 {
        let v = ((bits >> pos) & ((1u128 << n) - 1)) as u32;
        pos += n;
        v
    };
    let partition = read(part_bits);
    let rotation = read(rot_bits);
    let isel = read(isel_bits);
    let endpoints = (subsets * 2) as usize;
    // endpoints[e][channel]: R of every endpoint, then G, B, A
    let mut ep = [[0u32; 4]; 6];
    for ch in 0..3 {
        for e in ep.iter_mut().take(endpoints) {
            e[ch] = read(color_bits);
        }
    }
    if alpha_bits > 0 {
        for e in ep.iter_mut().take(endpoints) {
            e[3] = read(alpha_bits);
        }
    }
    let mut pbit = [0u32; 6];
    if ep_pbits > 0 {
        for p in pbit.iter_mut().take(endpoints) {
            *p = read(1);
        }
    } else if shared_pbits > 0 {
        for s in 0..subsets as usize {
            let p = read(1);
            pbit[2 * s] = p;
            pbit[2 * s + 1] = p;
        }
    }
    let has_p = ep_pbits + shared_pbits > 0;
    let expand = |v: u32, n: u32, p: u32| -> u32 {
        let (v, n) = if has_p { ((v << 1) | p, n + 1) } else { (v, n) };
        let v = v << (8 - n);
        v | (v >> n)
    };
    for (e, &p) in ep.iter_mut().zip(&pbit).take(endpoints) {
        for c in e.iter_mut().take(3) {
            *c = expand(*c, color_bits, p);
        }
        e[3] = if alpha_bits > 0 { expand(e[3], alpha_bits, p) } else { 255 };
    }
    // index sets follow the endpoints: the primary for every texel, then the secondary (modes 4 and 5)
    let mut idx = [0u32; 16];
    for i in 0..16 {
        let n = idx_bits - bc7_anchor(subsets, partition, i) as u32;
        idx[i as usize] = read(n);
    }
    let mut idx2 = [0u32; 16];
    if idx2_bits > 0 {
        for i in 0..16 {
            let n = idx2_bits - (i == 0) as u32;
            idx2[i as usize] = read(n);
        }
    }
    std::array::from_fn(|i| {
        let s = bc7_subset(subsets, partition, i as u32) as usize;
        let (e0, e1) = (ep[2 * s], ep[2 * s + 1]);
        // mode 4 index selection 1: color from the 3-bit set, alpha from the 2-bit set; modes 4/5 otherwise color
        // from the primary set, alpha from the secondary
        let (wc, wa) = if idx2_bits == 0 {
            let w = bc7_weight(idx_bits, idx[i]);
            (w, w)
        } else if isel == 0 {
            (bc7_weight(idx_bits, idx[i]), bc7_weight(idx2_bits, idx2[i]))
        } else {
            (bc7_weight(idx2_bits, idx2[i]), bc7_weight(idx_bits, idx[i]))
        };
        let lerp = |a: u32, b: u32, w: u32| (((64 - w) * a + w * b + 32) >> 6) as u8;
        let mut t = [lerp(e0[0], e1[0], wc), lerp(e0[1], e1[1], wc), lerp(e0[2], e1[2], wc), lerp(e0[3], e1[3], wa)];
        match rotation {
            1 => t.swap(3, 0),
            2 => t.swap(3, 1),
            3 => t.swap(3, 2),
            _ => {}
        }
        t
    })
}

// BC7 partition tables (D3D11 spec): the subset per texel (1 bit for 2 subsets, 2 for 3) and the anchor texels of
// subsets 1 and 2 (subset 0's is texel 0).

const P2: [u16; 64] = [
    0xcccc, 0x8888, 0xeeee, 0xecc8, 0xc880, 0xfeec, 0xfec8, 0xec80,
    0xc800, 0xffec, 0xfe80, 0xe800, 0xffe8, 0xff00, 0xfff0, 0xf000,
    0xf710, 0x008e, 0x7100, 0x08ce, 0x008c, 0x7310, 0x3100, 0x8cce,
    0x088c, 0x3110, 0x6666, 0x366c, 0x17e8, 0x0ff0, 0x718e, 0x399c,
    0xaaaa, 0xf0f0, 0x5a5a, 0x33cc, 0x3c3c, 0x55aa, 0x9696, 0xa55a,
    0x73ce, 0x13c8, 0x324c, 0x3bdc, 0x6996, 0xc33c, 0x9966, 0x0660,
    0x0272, 0x04e4, 0x4e40, 0x2720, 0xc936, 0x936c, 0x39c6, 0x639c,
    0x9336, 0x9cc6, 0x817e, 0xe718, 0xccf0, 0x0fcc, 0x7744, 0xee22,
];

const A2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,
    15,  2,  8,  2,  2,  8,  8, 15,  2,  8,  2,  2,  8,  8,  2,  2,
    15, 15,  6,  8,  2,  8, 15, 15,  2,  8,  2,  2,  2, 15, 15,  6,
     6,  2,  6,  8, 15, 15,  2,  2, 15, 15, 15, 15, 15,  2,  2, 15,
];

const P3: [u32; 64] = [
    0xaa685050, 0x6a5a5040, 0x5a5a4200, 0x5450a0a8, 0xa5a50000, 0xa0a05050, 0x5555a0a0, 0x5a5a5050,
    0xaa550000, 0xaa555500, 0xaaaa5500, 0x90909090, 0x94949494, 0xa4a4a4a4, 0xa9a59450, 0x2a0a4250,
    0xa5945040, 0x0a425054, 0xa5a5a500, 0x55a0a0a0, 0xa8a85454, 0x6a6a4040, 0xa4a45000, 0x1a1a0500,
    0x0050a4a4, 0xaaa59090, 0x14696914, 0x69691400, 0xa08585a0, 0xaa821414, 0x50a4a450, 0x6a5a0200,
    0xa9a58000, 0x5090a0a8, 0xa8a09050, 0x24242424, 0x00aa5500, 0x24924924, 0x24499224, 0x50a50a50,
    0x500aa550, 0xaaaa4444, 0x66660000, 0xa5a0a5a0, 0x50a050a0, 0x69286928, 0x44aaaa44, 0x66666600,
    0xaa444444, 0x54a854a8, 0x95809580, 0x96969600, 0xa85454a8, 0x80959580, 0xaa141414, 0x96960000,
    0xaaaa1414, 0xa05050a0, 0xa0a5a5a0, 0x96000000, 0x40804080, 0xa9a8a9a8, 0xaaaaaa44, 0x2a4a5254,
];

const A3: [[u8; 64]; 2] = [
    [
         3,  3, 15, 15,  8,  3, 15, 15,  8,  8,  6,  6,  6,  5,  3,  3,
         3,  3,  8, 15,  3,  3,  6, 10,  5,  8,  8,  6,  8,  5, 15, 15,
         8, 15,  3,  5,  6, 10,  8, 15, 15,  3, 15,  5, 15, 15, 15, 15,
         3, 15,  5,  5,  5,  8,  5, 10,  5, 10,  8, 13, 15, 12,  3,  3,
    ],
    [
        15,  8,  8,  3, 15, 15,  3,  8, 15, 15, 15, 15, 15, 15, 15,  8,
        15,  8, 15,  3, 15,  8, 15,  8,  3, 15,  6, 10, 15, 15, 10,  8,
        15,  3, 15, 10, 10,  8,  9, 10,  6, 15,  8, 15,  3,  6,  6,  8,
        15,  3, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,  3, 15, 15,  8,
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partition_tables_are_consistent() {
        for p in 0..64u32 {
            // texel 0 is subset 0's anchor; the other anchors lie in their own subsets
            assert_eq!(bc7_subset(2, p, 0), 0);
            assert_eq!(bc7_subset(2, p, A2[p as usize] as u32), 1, "P2 {p}");
            assert_eq!(bc7_subset(3, p, 0), 0);
            assert_eq!(bc7_subset(3, p, A3[0][p as usize] as u32), 1, "P3 {p} subset 1");
            assert_eq!(bc7_subset(3, p, A3[1][p as usize] as u32), 2, "P3 {p} subset 2");
            // every subset is used
            for s in 0..3 {
                assert!((0..16).any(|i| bc7_subset(3, p, i) == s), "P3 {p} misses subset {s}");
            }
            assert!((0..16).any(|i| bc7_subset(2, p, i) == 1), "P2 {p} misses subset 1");
        }
    }

    #[test]
    fn bc1_modes() {
        // color_0 = pure red (31, 0, 0), color_1 = black: 4-color mode
        let mut b = [0u8; 8];
        b[0..2].copy_from_slice(&(31u16 << 11).to_le_bytes());
        b[4] = 0b11_10_01_00; // texels 0..3 use indices 0, 1, 2, 3
        let t = bc1_block(&b, true);
        assert_eq!(t[0], [255, 0, 0, 255]);
        assert_eq!(t[1], [0, 0, 0, 255]);
        assert_eq!(t[2], [170, 0, 0, 255]);
        assert_eq!(t[3], [85, 0, 0, 255]);
        // swapped endpoints: 3-color mode, index 3 = transparent black, index 2 = the midpoint (127.5 -> 128 even)
        let mut s = [0u8; 8];
        s[2..4].copy_from_slice(&(31u16 << 11).to_le_bytes());
        s[4] = 0b11_10_01_00;
        let t = bc1_block(&s, true);
        assert_eq!(t[2], [128, 0, 0, 255]);
        assert_eq!(t[3], [0, 0, 0, 0]);
        // the same block as a BC3 color block stays 4-color
        let t = bc1_block(&s, false);
        assert_eq!(t[2], [85, 0, 0, 255]);
        assert_eq!(t[3], [170, 0, 0, 255]);
        // 5-bit endpoint 3 = 24.68 -> 25 (bit replication would give 24)
        let mut e = [0u8; 8];
        e[0..2].copy_from_slice(&(3u16 << 11).to_le_bytes());
        assert_eq!(bc1_block(&e, true)[0], [25, 0, 0, 255]);
    }

    #[test]
    fn bc4_palettes() {
        let mut b = [0u8; 8];
        b[0] = 255;
        b[1] = 0;
        // texel 0 index 2 = 6/7 * 255 = 218.57 -> 219
        b[2] = 2;
        assert_eq!(bc4_values(&b)[0], 219);
        b[0] = 0;
        b[1] = 255;
        // 6-value mode: index 6 = 0, index 7 = 255, index 2 = 1/5 * 255 = 51
        b[2] = 7;
        assert_eq!(bc4_values(&b)[0], 255);
        b[2] = 6;
        assert_eq!(bc4_values(&b)[0], 0);
        b[2] = 2;
        assert_eq!(bc4_values(&b)[0], 51);
    }

    #[test]
    fn bc7_mode6_solid() {
        // mode 6 (bit 6 set), all endpoints 0x7f with p-bits 1 -> 255, all indices 0: opaque white
        let mut v: u128 = 1 << 6;
        let mut pos = 7;
        for _ in 0..8 {
            v |= 0x7f << pos;
            pos += 7;
        }
        v |= 1 << pos; // p-bit endpoint 0
        pos += 1;
        v |= 1 << pos; // p-bit endpoint 1
        let t = bc7_block(&v.to_le_bytes());
        assert!(t.iter().all(|&px| px == [255, 255, 255, 255]));
        assert_eq!(bc7_block(&[0u8; 16]), [[0; 4]; 16]);
    }

    #[test]
    fn f16_conversion() {
        use crate::f16_bits;
        assert_eq!(f16_bits(0.0), 0);
        assert_eq!(f16_bits(1.0), 0x3c00);
        assert_eq!(f16_bits(-2.0), 0xc000);
        assert_eq!(f16_bits(0.5), 0x3800);
        assert_eq!(f16_bits(65504.0), 0x7bff);
        assert_eq!(f16_bits(1e6), 0x7c00);
        assert_eq!(f16_bits(5.960_464_5e-8), 1); // smallest subnormal
        assert_eq!(f16_bits(1.0 + 1.0 / 2048.0), 0x3c00); // tie -> even
        assert_eq!(f16_bits(1.0 + 3.0 / 2048.0), 0x3c02);
    }
}
