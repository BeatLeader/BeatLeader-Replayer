//! Crunched textures (Unity's `DXT1Crunched` / `DXT5Crunched`) -> the DXT blocks the viewer uploads (BC1 / BC3). The
//! image data is a `.crn` file: a header, Huffman-coded endpoint and selector palettes, and per mip level a stream of
//! block references into them.
//!
//! Ported from the crunch decoder Unity ships (Unity-Technologies/crunch, branch `unity`: inc/crn_decomp.h,
//! inc/crn_defs.h), whose block coding differs from BinomialLLC/crunch's: per 2x2 block group a reference code (a new
//! endpoint by delta, the left block's endpoint or the one above), no chunk tiling. Only DXT1 / DXT5 are decoded.
//!
//! The original license notice, as the zlib license requires (this file is an altered, Rust port of crn_decomp.h /
//! crn_defs.h):
//!
//! ```text
//! crunch/crnlib uses the ZLIB license:
//! http://opensource.org/licenses/Zlib
//!
//! Copyright (c) 2010-2016 Richard Geldreich, Jr. and Binomial LLC
//!
//! This software is provided 'as-is', without any express or implied
//! warranty.  In no event will the authors be held liable for any damages
//! arising from the use of this software.
//!
//! Permission is granted to anyone to use this software for any purpose,
//! including commercial applications, and to alter it and redistribute it
//! freely, subject to the following restrictions:
//!
//! 1. The origin of this software must not be misrepresented; you must not
//! claim that you wrote the original software. If you use this software
//! in a product, an acknowledgment in the product documentation would be
//! appreciated but is not required.
//!
//! 2. Altered source versions must be plainly marked as such, and must not be
//! misrepresented as being the original software.
//!
//! 3. This notice may not be removed or altered from any source distribution.
//! ```

// crn_format
pub const CRN_FMT_DXT1: u32 = 0;
pub const CRN_FMT_DXT5: u32 = 2;

/// MSB-first bit reader (symbol_codec); past the end it reads zero bits.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    count: u32,
    /// Bits consumed.
    read: u64,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Bits<'a> {
        Bits { data, pos: 0, buf: 0, count: 0, read: 0 }
    }

    #[inline]
    fn refill(&mut self) {
        while self.count <= 56 {
            let b = if self.pos < self.data.len() {
                self.pos += 1;
                self.data[self.pos - 1]
            } else {
                0
            };
            self.buf |= (b as u64) << (56 - self.count);
            self.count += 8;
        }
    }

    #[inline]
    fn bits(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let r = self.peek(n);
        self.consume(n);
        r
    }

    #[inline]
    fn peek(&mut self, n: u32) -> u32 {
        if self.count < n {
            self.refill();
        }
        (self.buf >> (64 - n)) as u32
    }

    #[inline]
    fn consume(&mut self, n: u32) {
        self.buf <<= n;
        self.count -= n;
        self.read += n as u64;
    }
}

const MAX_CODE_SIZE: usize = 16;
const TABLE_BITS: u32 = 11;
const MAX_SYMS: u32 = 8192;

/// A canonical Huffman code (prefix_coding::decoder_tables: codes assigned in order of length, then symbol).
struct Huffman {
    /// Per code length: the first canonical code, the code count, the offset into `sorted`.
    first: [u32; MAX_CODE_SIZE + 1],
    count: [u32; MAX_CODE_SIZE + 1],
    offset: [u32; MAX_CODE_SIZE + 1],
    sorted: Vec<u16>,
    /// TABLE_BITS-bit lookup: symbol | length << 16 (u32::MAX: a longer code).
    lookup: Vec<u32>,
    min_len: u32,
    max_len: u32,
}

impl Huffman {
    fn new(sizes: &[u8]) -> Result<Huffman, String> {
        let mut count = [0u32; MAX_CODE_SIZE + 1];
        for &s in sizes {
            if s as usize > MAX_CODE_SIZE {
                return Err(format!("crunch: code size {s}"));
            }
            if s > 0 {
                count[s as usize] += 1;
            }
        }
        let (mut first, mut offset) = ([0u32; MAX_CODE_SIZE + 1], [0u32; MAX_CODE_SIZE + 1]);
        let (mut code, mut used, mut min_len, mut max_len) = (0u32, 0u32, u32::MAX, 0u32);
        for len in 1..=MAX_CODE_SIZE {
            first[len] = code;
            offset[len] = used;
            if count[len] > 0 {
                min_len = min_len.min(len as u32);
                max_len = max_len.max(len as u32);
            }
            code = (code + count[len]) << 1;
            used += count[len];
        }
        if max_len == 0 {
            return Err("crunch: a Huffman model without codes".into());
        }
        let mut sorted = vec![0u16; used as usize];
        let mut pos = offset;
        for (sym, &s) in sizes.iter().enumerate() {
            if s > 0 {
                sorted[pos[s as usize] as usize] = sym as u16;
                pos[s as usize] += 1;
            }
        }
        let mut lookup = vec![u32::MAX; 1 << TABLE_BITS];
        for len in 1..=(TABLE_BITS as usize).min(MAX_CODE_SIZE) {
            for k in 0..count[len] {
                let code = first[len] + k;
                let sym = sorted[(offset[len] + k) as usize] as u32;
                let fill = TABLE_BITS - len as u32;
                let base = (code << fill) as usize;
                for j in 0..(1usize << fill) {
                    lookup[base + j] = sym | (len as u32) << 16;
                }
            }
        }
        Ok(Huffman { first, count, offset, sorted, lookup, min_len, max_len })
    }

    #[inline]
    fn decode(&self, b: &mut Bits) -> u32 {
        let t = self.lookup[b.peek(TABLE_BITS) as usize];
        if t != u32::MAX {
            b.consume(t >> 16);
            return t & 0xffff;
        }
        let start = self.min_len.max(TABLE_BITS + 1);
        for len in start..=self.max_len {
            let code = b.peek(len);
            let l = len as usize;
            if code >= self.first[l] && code - self.first[l] < self.count[l] {
                b.consume(len);
                return self.sorted[(self.offset[l] + code - self.first[l]) as usize] as u32;
            }
        }
        // a corrupt stream (the reference decoder asserts and returns 0)
        b.consume(self.max_len);
        0
    }
}

/// symbol_codec::decode_receive_static_data_model: a model's code sizes, themselves Huffman-coded with run codes.
fn receive_model(b: &mut Bits) -> Result<Option<Huffman>, String> {
    // math::total_bits(cMaxSupportedSyms) = 14
    let total = b.bits(32 - MAX_SYMS.leading_zeros()) as usize;
    if total == 0 {
        return Ok(None);
    }
    const MOST_PROBABLE: [usize; 21] = [17, 18, 19, 20, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 16];
    let n = b.bits(5) as usize;
    if !(1..=21).contains(&n) {
        return Err("crunch: bad code-length code count".into());
    }
    let mut cl = [0u8; 21];
    for &sym in MOST_PROBABLE.iter().take(n) {
        cl[sym] = b.bits(3) as u8;
    }
    let dm = Huffman::new(&cl)?;
    let mut sizes = vec![0u8; total];
    let mut ofs = 0;
    while ofs < total {
        let left = total - ofs;
        let code = dm.decode(b);
        match code {
            0..=16 => {
                sizes[ofs] = code as u8;
                ofs += 1;
            }
            17 | 18 => {
                let len = if code == 17 { b.bits(3) as usize + 3 } else { b.bits(7) as usize + 11 };
                if len > left {
                    return Err("crunch: zero run past the end".into());
                }
                ofs += len;
            }
            19 | 20 => {
                let len = if code == 19 { b.bits(2) as usize + 3 } else { b.bits(6) as usize + 7 };
                if ofs == 0 || len > left || sizes[ofs - 1] == 0 {
                    return Err("crunch: bad repeat run".into());
                }
                let prev = sizes[ofs - 1];
                sizes[ofs..ofs + len].fill(prev);
                ofs += len;
            }
            _ => return Err("crunch: bad code-length symbol".into()),
        }
    }
    Huffman::new(&sizes).map(Some)
}

fn be(d: &[u8], at: usize, n: usize) -> Result<u32, String> {
    let s = d.get(at..at + n).ok_or("crunch: header truncated")?;
    Ok(s.iter().fold(0u32, |v, &x| (v << 8) | x as u32))
}

#[derive(Debug, Clone, Copy)]
struct Palette {
    ofs: u32,
    size: u32,
    num: u32,
}

/// crn_header (big-endian packed fields).
#[derive(Debug, Clone)]
pub struct CrnHeader {
    pub width: u32,
    pub height: u32,
    pub levels: u32,
    pub faces: u32,
    pub format: u32,
    color_endpoints: Palette,
    color_selectors: Palette,
    alpha_endpoints: Palette,
    alpha_selectors: Palette,
    tables_size: u32,
    tables_ofs: u32,
    level_ofs: Vec<u32>,
}

pub fn header(d: &[u8]) -> Result<CrnHeader, String> {
    if be(d, 0, 2)? != (b'H' as u32) << 8 | b'x' as u32 {
        return Err("crunch: not a .crn file".into());
    }
    let pal = |at: usize| -> Result<Palette, String> { Ok(Palette { ofs: be(d, at, 3)?, size: be(d, at + 3, 3)?, num: be(d, at + 6, 2)? }) };
    let levels = be(d, 16, 1)?;
    let mut level_ofs = Vec::new();
    for i in 0..levels as usize {
        level_ofs.push(be(d, 70 + 4 * i, 4)?);
    }
    Ok(CrnHeader {
        width: be(d, 12, 2)?,
        height: be(d, 14, 2)?,
        levels,
        faces: be(d, 17, 1)?,
        format: be(d, 18, 1)?,
        color_endpoints: pal(33)?,
        color_selectors: pal(41)?,
        alpha_endpoints: pal(49)?,
        alpha_selectors: pal(57)?,
        tables_size: be(d, 65, 2)?,
        tables_ofs: be(d, 67, 3)?,
        level_ofs,
    })
}

fn slice(d: &[u8], ofs: u32, size: u32) -> Result<&[u8], String> {
    d.get(ofs as usize..ofs as usize + size as usize).ok_or_else(|| "crunch: section past the end".to_string())
}

pub struct Decoded {
    pub header: CrnHeader,
    /// 8 (DXT1) or 16 (DXT5)
    pub block_bytes: u32,
    /// Per level, per face: the DXT blocks, row after row.
    pub levels: Vec<Vec<Vec<u8>>>,
    /// Per level: the bits the decode read and the stream's bits (a correct decode reads to the last byte).
    pub level_bits: Vec<(u64, u64)>,
}

#[derive(Clone, Copy, Default)]
struct BlockBuf {
    reference: u8,
    color: u32,
    alpha0: u32,
}

/// Decodes every level of a `.crn` file to DXT1 / DXT5 blocks (crn_unpacker::init + unpack_level per level).
pub fn decode(d: &[u8]) -> Result<Decoded, String> {
    let h = header(d)?;
    let dxt5 = match h.format {
        CRN_FMT_DXT1 => false,
        CRN_FMT_DXT5 => true,
        f => return Err(format!("crunch format {f} not decoded")),
    };
    if h.color_endpoints.num == 0 || (dxt5 && h.alpha_endpoints.num == 0) {
        return Err("crunch: no endpoints".into());
    }
    // init_tables
    let mut b = Bits::new(slice(d, h.tables_ofs, h.tables_size)?);
    let reference = receive_model(&mut b)?.ok_or("crunch: no reference model")?;
    let endpoint_delta0 = receive_model(&mut b)?.ok_or("crunch: no endpoint model")?;
    let selector_delta0 = receive_model(&mut b)?.ok_or("crunch: no selector model")?;
    let (endpoint_delta1, selector_delta1) = if h.alpha_endpoints.num > 0 {
        (receive_model(&mut b)?, receive_model(&mut b)?)
    } else {
        (None, None)
    };
    // decode_color_endpoints (DXT: two models, 5 / 6 / 5-bit deltas of both 565 colors)
    let mut color_endpoints = Vec::with_capacity(h.color_endpoints.num as usize);
    {
        let mut b = Bits::new(slice(d, h.color_endpoints.ofs, h.color_endpoints.size)?);
        let m0 = receive_model(&mut b)?.ok_or("crunch: no endpoint palette model")?;
        let m1 = receive_model(&mut b)?.ok_or("crunch: no endpoint palette model")?;
        let (mut a, mut bb, mut c, mut dd, mut e, mut f) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
        for _ in 0..h.color_endpoints.num {
            a = (a + m0.decode(&mut b)) & 31;
            bb = (bb + m1.decode(&mut b)) & 63;
            c = (c + m0.decode(&mut b)) & 31;
            dd = (dd + m0.decode(&mut b)) & 31;
            e = (e + m1.decode(&mut b)) & 63;
            f = (f + m0.decode(&mut b)) & 31;
            color_endpoints.push(c | bb << 5 | a << 11 | f << 16 | e << 21 | dd << 27);
        }
    }
    // decode_color_selectors: XOR deltas of the linear selectors, then to DXT1's index order
    let mut color_selectors = Vec::with_capacity(h.color_selectors.num as usize);
    {
        let mut b = Bits::new(slice(d, h.color_selectors.ofs, h.color_selectors.size)?);
        let m = receive_model(&mut b)?.ok_or("crunch: no selector palette model")?;
        let mut s = 0u32;
        for _ in 0..h.color_selectors.num {
            for j in (0..32).step_by(4) {
                s ^= m.decode(&mut b) << j;
            }
            color_selectors.push(((s ^ s << 1) & 0xAAAA_AAAA) | (s >> 1 & 0x5555_5555));
        }
    }
    let (mut alpha_endpoints, mut alpha_selectors) = (Vec::new(), Vec::new());
    if h.alpha_endpoints.num > 0 {
        let mut b = Bits::new(slice(d, h.alpha_endpoints.ofs, h.alpha_endpoints.size)?);
        let m = receive_model(&mut b)?.ok_or("crunch: no alpha endpoint model")?;
        let (mut a, mut c) = (0u32, 0u32);
        for _ in 0..h.alpha_endpoints.num {
            a = (a + m.decode(&mut b)) & 255;
            c = (c + m.decode(&mut b)) & 255;
            alpha_endpoints.push(a | c << 8);
        }
        // decode_alpha_selectors: 2 x 24 bits of linear 3-bit selectors (XOR deltas) -> DXT5 order, as 3 x u16
        const DXT5_FROM_LINEAR: [u32; 8] = [0, 2, 3, 4, 5, 6, 7, 1];
        let from_linear: Vec<u32> = (0..64).map(|i| DXT5_FROM_LINEAR[i & 7] | DXT5_FROM_LINEAR[i >> 3] << 3).collect();
        let mut b = Bits::new(slice(d, h.alpha_selectors.ofs, h.alpha_selectors.size)?);
        let m = receive_model(&mut b)?.ok_or("crunch: no alpha selector model")?;
        let (mut s0_linear, mut s1_linear) = (0u32, 0u32);
        for _ in 0..h.alpha_selectors.num {
            let (mut s0, mut s1) = (0u32, 0u32);
            for j in (0..24).step_by(6) {
                s0_linear ^= m.decode(&mut b) << j;
                s0 |= from_linear[(s0_linear >> j & 0x3f) as usize] << j;
            }
            for j in (0..24).step_by(6) {
                s1_linear ^= m.decode(&mut b) << j;
                s1 |= from_linear[(s1_linear >> j & 0x3f) as usize] << j;
            }
            alpha_selectors.push(s0 & 0xffff);
            alpha_selectors.push((s0 >> 16 | s1 << 8) & 0xffff);
            alpha_selectors.push(s1 >> 8 & 0xffff);
        }
    }
    let block_bytes = if dxt5 { 16 } else { 8 };
    let (nce, nae) = (color_endpoints.len() as u32, alpha_endpoints.len() as u32);
    let mut out = Vec::with_capacity(h.levels as usize);
    let mut level_bits = Vec::with_capacity(h.levels as usize);
    // m_block_buffer: lives across levels and faces, as in the reference decoder
    let mut buffer: Vec<BlockBuf> = Vec::new();
    for level in 0..h.levels {
        let start = h.level_ofs[level as usize];
        let end = if level + 1 < h.levels { h.level_ofs[level as usize + 1] } else { d.len() as u32 };
        if end <= start || end as usize > d.len() {
            return Err(format!("crunch: level {level} out of range"));
        }
        let mut b = Bits::new(&d[start as usize..end as usize]);
        let (w, hh) = ((h.width >> level).max(1), (h.height >> level).max(1));
        let (bx, by) = (w.div_ceil(4), hh.div_ceil(4));
        // the 2x2 block groups cover an even block count
        let (width, height) = ((bx + 1) & !1, (by + 1) & !1);
        if buffer.len() < width as usize {
            buffer.resize(width as usize, BlockBuf::default());
        }
        let (mut color, mut alpha0, mut group) = (0u32, 0u32, 0u32);
        let mut faces = Vec::with_capacity(h.faces as usize);
        for _ in 0..h.faces {
            let mut px = vec![0u8; (bx * by * block_bytes) as usize];
            for y in 0..height {
                for x in 0..width {
                    if y & 1 == 0 && x & 1 == 0 {
                        group = reference.decode(&mut b);
                    }
                    let cell = &mut buffer[x as usize];
                    let r = if y & 1 != 0 {
                        cell.reference as u32
                    } else {
                        let r = group & 3;
                        group >>= 2;
                        cell.reference = (group & 3) as u8;
                        group >>= 2;
                        r
                    };
                    match r {
                        0 => {
                            color += endpoint_delta0.decode(&mut b);
                            if color >= nce {
                                color -= nce;
                            }
                            cell.color = color;
                            if dxt5 {
                                alpha0 += endpoint_delta1.as_ref().map_or(0, |m| m.decode(&mut b));
                                if alpha0 >= nae {
                                    alpha0 -= nae;
                                }
                                cell.alpha0 = alpha0;
                            }
                        }
                        1 => {
                            cell.color = color;
                            cell.alpha0 = alpha0;
                        }
                        _ => {
                            color = cell.color;
                            alpha0 = cell.alpha0;
                        }
                    }
                    let cs = selector_delta0.decode(&mut b) as usize;
                    let as0 = if dxt5 { selector_delta1.as_ref().map_or(0, |m| m.decode(&mut b)) as usize } else { 0 };
                    if x < bx && y < by {
                        let o = ((y * bx + x) * block_bytes) as usize;
                        let ce = *color_endpoints.get(color as usize).ok_or("crunch: endpoint index")?;
                        let sel = *color_selectors.get(cs).ok_or("crunch: selector index")?;
                        let words: [u32; 4];
                        let n = if dxt5 {
                            let ae = *alpha_endpoints.get(alpha0 as usize).ok_or("crunch: alpha endpoint index")?;
                            let s = alpha_selectors.get(as0 * 3..as0 * 3 + 3).ok_or("crunch: alpha selector index")?;
                            words = [ae | s[0] << 16, s[1] | s[2] << 16, ce, sel];
                            4
                        } else {
                            words = [ce, sel, 0, 0];
                            2
                        };
                        for (k, wv) in words.iter().take(n).enumerate() {
                            px[o + 4 * k..o + 4 * k + 4].copy_from_slice(&wv.to_le_bytes());
                        }
                    }
                }
            }
            faces.push(px);
        }
        out.push(faces);
        level_bits.push((b.read, (end - start) as u64 * 8));
    }
    Ok(Decoded { header: h, block_bytes, levels: out, level_bits })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MSB-first bit writer for hand-made streams.
    struct W {
        out: Vec<u8>,
        acc: u64,
        n: u32,
    }

    impl W {
        fn new() -> W {
            W { out: Vec::new(), acc: 0, n: 0 }
        }
        fn put(&mut self, v: u32, bits: u32) {
            for i in (0..bits).rev() {
                self.acc = self.acc << 1 | (v >> i & 1) as u64;
                self.n += 1;
                if self.n == 8 {
                    self.out.push(self.acc as u8);
                    self.acc = 0;
                    self.n = 0;
                }
            }
        }
        fn finish(mut self) -> Vec<u8> {
            if self.n > 0 {
                self.out.push((self.acc << (8 - self.n)) as u8);
            }
            self.out
        }
        /// A model whose `syms` symbols all have code length `len` (2^len = syms), its code sizes sent through a
        /// code-length code where only `len` and 0 have (1-bit) codes.
        fn flat_model(&mut self, syms: u32, len: u32) {
            self.put(syms, 14);
            // code-length codes: send the first 4 + up to `len`'s position; give `len` code size 1 and 0 code size 1
            let order = [17usize, 18, 19, 20, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 16];
            let pos = order.iter().position(|&s| s == len as usize).unwrap();
            self.put(pos as u32 + 1, 5);
            for &s in order.iter().take(pos + 1) {
                self.put(if s == len as usize || s == 0 { 1 } else { 0 }, 3);
            }
            // canonical: symbol 0 -> code 0, symbol `len` -> code 1
            for _ in 0..syms {
                self.put(1, 1);
            }
        }
    }

    #[test]
    fn canonical_codes() {
        // sizes: A=2, B=1, C=3, D=3 -> B=0, A=10, C=110, D=111
        let h = Huffman::new(&[2, 1, 3, 3]).unwrap();
        let mut b = Bits::new(&[0b0101_1011, 0b1000_0000]);
        let got: Vec<u32> = (0..5).map(|_| h.decode(&mut b)).collect();
        assert_eq!(got, vec![1, 0, 2, 3, 1]);
    }

    #[test]
    fn received_model_reads_flat_sizes() {
        let mut w = W::new();
        w.flat_model(4, 2);
        // then the symbols 3, 0, 2 with 2-bit codes
        w.put(0b11, 2);
        w.put(0b00, 2);
        w.put(0b10, 2);
        let data = w.finish();
        let mut b = Bits::new(&data);
        let m = receive_model(&mut b).unwrap().unwrap();
        assert_eq!((m.decode(&mut b), m.decode(&mut b), m.decode(&mut b)), (3, 0, 2));
    }

    /// A one-level 8x4 DXT1 .crn made by hand: two blocks, endpoints {0x001F_F800, 0x07E0_0000}, selectors {0, -1}.
    #[test]
    fn dxt1_two_blocks() {
        // palettes
        let mut ce = W::new();
        // two endpoint models of 64 symbols (6-bit codes) carrying the deltas literally
        ce.flat_model(64, 6);
        ce.flat_model(64, 6);
        // endpoint 0: color0 R=31 (a), G=0, B=0; color1 = 0 -> words a=31, b=0, c=0, d=0, e=0, f=0
        // endpoint 1: color0 G=63 -> deltas a=-31 (=1 mod 32), b=63, c=0, d=0, e=0, f=0
        for (v, _) in [(31, 0), (0, 1), (0, 0), (0, 0), (0, 1), (0, 0)] {
            ce.put(v, 6);
        }
        for (v, _) in [(1, 0), (63, 1), (0, 0), (0, 0), (0, 1), (0, 0)] {
            ce.put(v, 6);
        }
        let ce = ce.finish();
        let mut cs = W::new();
        cs.flat_model(16, 4);
        // selector 0: all 0; selector 1: XOR delta 0xF per nibble -> s = 0xFFFF_FFFF (linear 3 everywhere)
        for _ in 0..8 {
            cs.put(0, 4);
        }
        for _ in 0..8 {
            cs.put(15, 4);
        }
        let cs = cs.finish();
        let mut tb = W::new();
        tb.flat_model(256, 8); // reference model
        tb.flat_model(64, 6); // endpoint delta
        tb.flat_model(16, 4); // selector delta (symbol = the selector index)
        let tb = tb.finish();
        let mut lv = W::new();
        // one 2x2 group (only the top row is visible: 2 x 1 blocks, padded to 2 x 2): references block (0,0) new,
        // its lower neighbour "left" (1), block (1,0) new, its lower neighbour 1 -> bits 0 | 1<<2 | 0<<4 | 1<<6
        lv.put(0b0100_0100, 8);
        // block (0,0): endpoint delta 0, selector 0; block (1,0): endpoint delta 1, selector 1
        lv.put(0, 6);
        lv.put(0, 4);
        lv.put(1, 6);
        lv.put(1, 4);
        // the padding row: two blocks with reference 1 (no endpoint delta), selectors 0
        lv.put(0, 4);
        lv.put(0, 4);
        let lv = lv.finish();
        let mut d = vec![0u8; 74];
        d[0] = b'H';
        d[1] = b'x';
        d[3] = 74; // header size
        d[13] = 8; // width
        d[15] = 4; // height
        d[16] = 1; // levels
        d[17] = 1; // faces
        d[18] = CRN_FMT_DXT1 as u8;
        let put_pal = |d: &mut Vec<u8>, at: usize, ofs: usize, size: usize, num: u32| {
            d[at..at + 3].copy_from_slice(&(ofs as u32).to_be_bytes()[1..]);
            d[at + 3..at + 6].copy_from_slice(&(size as u32).to_be_bytes()[1..]);
            d[at + 6..at + 8].copy_from_slice(&(num as u16).to_be_bytes());
        };
        let mut ofs = 74;
        put_pal(&mut d, 33, ofs, ce.len(), 2);
        ofs += ce.len();
        put_pal(&mut d, 41, ofs, cs.len(), 2);
        ofs += cs.len();
        d[65..67].copy_from_slice(&(tb.len() as u16).to_be_bytes());
        d[67..70].copy_from_slice(&(ofs as u32).to_be_bytes()[1..]);
        let tables_at = ofs;
        ofs += tb.len();
        d[70..74].copy_from_slice(&(ofs as u32).to_be_bytes());
        d.extend_from_slice(&ce);
        d.extend_from_slice(&cs);
        assert_eq!(d.len(), tables_at);
        d.extend_from_slice(&tb);
        d.extend_from_slice(&lv);
        let dec = decode(&d).unwrap();
        assert_eq!((dec.block_bytes, dec.levels.len(), dec.levels[0].len()), (8, 1, 1));
        let px = &dec.levels[0][0];
        // block 0: color0 = R 31 (0xF800), color1 0, selectors 0
        assert_eq!(&px[0..8], &[0x00, 0xF8, 0, 0, 0, 0, 0, 0]);
        // block 1: endpoint 1 = G 63 (0x07E0), selectors linear 3 -> DXT1 index 1 everywhere (0x55555555)
        assert_eq!(&px[8..16], &[0xE0, 0x07, 0, 0, 0x55, 0x55, 0x55, 0x55]);
    }
}
