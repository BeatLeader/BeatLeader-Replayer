mod huffman;

use huffman::{receive_model, BitReader};

pub const CRN_FMT_DXT1: u32 = 0;

pub const CRN_FMT_DXT5: u32 = 2;

fn read_be(d: &[u8], at: usize, n: usize) -> Result<u32, String> {
    let s = d.get(at..at + n).ok_or("crunch: header truncated")?;
    Ok(s.iter().fold(0u32, |v, &x| (v << 8) | x as u32))
}

#[derive(Debug, Clone, Copy)]
struct Palette {
    ofs: u32,
    size: u32,
    num: u32,
}

/// crnlib crn_header (big-endian packed fields).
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
    if read_be(d, 0, 2)? != (b'H' as u32) << 8 | b'x' as u32 {
        return Err("crunch: not a .crn file".into());
    }
    let pal = |at: usize| -> Result<Palette, String> {
        Ok(Palette {
            ofs: read_be(d, at, 3)?,
            size: read_be(d, at + 3, 3)?,
            num: read_be(d, at + 6, 2)?,
        })
    };
    let levels = read_be(d, 16, 1)?;
    let mut level_ofs = Vec::new();
    for i in 0..levels as usize {
        level_ofs.push(read_be(d, 70 + 4 * i, 4)?);
    }
    Ok(CrnHeader {
        width: read_be(d, 12, 2)?,
        height: read_be(d, 14, 2)?,
        levels,
        faces: read_be(d, 17, 1)?,
        format: read_be(d, 18, 1)?,
        color_endpoints: pal(33)?,
        color_selectors: pal(41)?,
        alpha_endpoints: pal(49)?,
        alpha_selectors: pal(57)?,
        tables_size: read_be(d, 65, 2)?,
        tables_ofs: read_be(d, 67, 3)?,
        level_ofs,
    })
}

fn slice(d: &[u8], ofs: u32, size: u32) -> Result<&[u8], String> {
    d.get(ofs as usize..ofs as usize + size as usize)
        .ok_or_else(|| "crunch: section past the end".to_string())
}

pub struct Decoded {
    pub header: CrnHeader,
    pub block_bytes: u32,
    pub levels: Vec<Vec<Vec<u8>>>,
    pub level_bits: Vec<(u64, u64)>,
}

#[derive(Clone, Copy, Default)]
struct BlockBuf {
    reference: u8,
    color: u32,
    alpha0: u32,
}

/// crnlib crn_unpacker::init + unpack_level per level.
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
    let mut b = BitReader::new(slice(d, h.tables_ofs, h.tables_size)?);
    let reference = receive_model(&mut b)?.ok_or("crunch: no reference model")?;
    let endpoint_delta0 = receive_model(&mut b)?.ok_or("crunch: no endpoint model")?;
    let selector_delta0 = receive_model(&mut b)?.ok_or("crunch: no selector model")?;
    let (endpoint_delta1, selector_delta1) = if h.alpha_endpoints.num > 0 {
        (receive_model(&mut b)?, receive_model(&mut b)?)
    } else {
        (None, None)
    };
    // crnlib decode_color_endpoints
    let mut color_endpoints = Vec::with_capacity(h.color_endpoints.num as usize);
    {
        let mut b = BitReader::new(slice(d, h.color_endpoints.ofs, h.color_endpoints.size)?);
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
    // crnlib decode_color_selectors
    let mut color_selectors = Vec::with_capacity(h.color_selectors.num as usize);
    {
        let mut b = BitReader::new(slice(d, h.color_selectors.ofs, h.color_selectors.size)?);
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
        let mut b = BitReader::new(slice(d, h.alpha_endpoints.ofs, h.alpha_endpoints.size)?);
        let m = receive_model(&mut b)?.ok_or("crunch: no alpha endpoint model")?;
        let (mut a, mut c) = (0u32, 0u32);
        for _ in 0..h.alpha_endpoints.num {
            a = (a + m.decode(&mut b)) & 255;
            c = (c + m.decode(&mut b)) & 255;
            alpha_endpoints.push(a | c << 8);
        }
        // crnlib decode_alpha_selectors
        const DXT5_FROM_LINEAR: [u32; 8] = [0, 2, 3, 4, 5, 6, 7, 1];
        let from_linear: Vec<u32> = (0..64)
            .map(|i| DXT5_FROM_LINEAR[i & 7] | DXT5_FROM_LINEAR[i >> 3] << 3)
            .collect();
        let mut b = BitReader::new(slice(d, h.alpha_selectors.ofs, h.alpha_selectors.size)?);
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
    // crnlib's m_block_buffer: lives across levels and faces
    let mut buffer: Vec<BlockBuf> = Vec::new();
    for level in 0..h.levels {
        let start = h.level_ofs[level as usize];
        let end = if level + 1 < h.levels {
            h.level_ofs[level as usize + 1]
        } else {
            d.len() as u32
        };
        if end <= start || end as usize > d.len() {
            return Err(format!("crunch: level {level} out of range"));
        }
        let mut b = BitReader::new(&d[start as usize..end as usize]);
        let (w, hh) = ((h.width >> level).max(1), (h.height >> level).max(1));
        let (bx, by) = (w.div_ceil(4), hh.div_ceil(4));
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
                    let as0 = if dxt5 {
                        selector_delta1.as_ref().map_or(0, |m| m.decode(&mut b)) as usize
                    } else {
                        0
                    };
                    if x < bx && y < by {
                        let o = ((y * bx + x) * block_bytes) as usize;
                        let ce = *color_endpoints
                            .get(color as usize)
                            .ok_or("crunch: endpoint index")?;
                        let sel = *color_selectors.get(cs).ok_or("crunch: selector index")?;
                        let words: [u32; 4];
                        let n = if dxt5 {
                            let ae = *alpha_endpoints
                                .get(alpha0 as usize)
                                .ok_or("crunch: alpha endpoint index")?;
                            let s = alpha_selectors
                                .get(as0 * 3..as0 * 3 + 3)
                                .ok_or("crunch: alpha selector index")?;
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
    Ok(Decoded {
        header: h,
        block_bytes,
        levels: out,
        level_bits,
    })
}

#[cfg(test)]
mod tests {
    use super::huffman::Huffman;
    use super::*;

    struct BitWriter {
        out: Vec<u8>,
        acc: u64,
        n: u32,
    }

    impl BitWriter {
        fn new() -> BitWriter {
            BitWriter {
                out: Vec::new(),
                acc: 0,
                n: 0,
            }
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
        fn flat_model(&mut self, syms: u32, len: u32) {
            self.put(syms, 14);
            let order = [
                17usize, 18, 19, 20, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 16,
            ];
            let pos = order.iter().position(|&s| s == len as usize).unwrap();
            self.put(pos as u32 + 1, 5);
            for &s in order.iter().take(pos + 1) {
                self.put(if s == len as usize || s == 0 { 1 } else { 0 }, 3);
            }
            for _ in 0..syms {
                self.put(1, 1);
            }
        }
    }

    #[test]
    fn canonical_codes() {
        let h = Huffman::new(&[2, 1, 3, 3]).unwrap();
        let mut b = BitReader::new(&[0b0101_1011, 0b1000_0000]);
        let got: Vec<u32> = (0..5).map(|_| h.decode(&mut b)).collect();
        assert_eq!(got, vec![1, 0, 2, 3, 1]);
    }

    #[test]
    fn received_model_reads_flat_sizes() {
        let mut w = BitWriter::new();
        w.flat_model(4, 2);
        w.put(0b11, 2);
        w.put(0b00, 2);
        w.put(0b10, 2);
        let data = w.finish();
        let mut b = BitReader::new(&data);
        let m = receive_model(&mut b).unwrap().unwrap();
        assert_eq!(
            (m.decode(&mut b), m.decode(&mut b), m.decode(&mut b)),
            (3, 0, 2)
        );
    }

    #[test]
    fn dxt1_two_blocks() {
        let mut ce = BitWriter::new();
        ce.flat_model(64, 6);
        ce.flat_model(64, 6);
        for (v, _) in [(31, 0), (0, 1), (0, 0), (0, 0), (0, 1), (0, 0)] {
            ce.put(v, 6);
        }
        for (v, _) in [(1, 0), (63, 1), (0, 0), (0, 0), (0, 1), (0, 0)] {
            ce.put(v, 6);
        }
        let ce = ce.finish();
        let mut cs = BitWriter::new();
        cs.flat_model(16, 4);
        for _ in 0..8 {
            cs.put(0, 4);
        }
        for _ in 0..8 {
            cs.put(15, 4);
        }
        let cs = cs.finish();
        let mut tb = BitWriter::new();
        tb.flat_model(256, 8);
        tb.flat_model(64, 6);
        tb.flat_model(16, 4);
        let tb = tb.finish();
        let mut lv = BitWriter::new();
        lv.put(0b0100_0100, 8);
        lv.put(0, 6);
        lv.put(0, 4);
        lv.put(1, 6);
        lv.put(1, 4);
        lv.put(0, 4);
        lv.put(0, 4);
        let lv = lv.finish();
        let mut d = vec![0u8; 74];
        d[0] = b'H';
        d[1] = b'x';
        d[3] = 74;
        d[13] = 8;
        d[15] = 4;
        d[16] = 1;
        d[17] = 1;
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
        assert_eq!(
            (dec.block_bytes, dec.levels.len(), dec.levels[0].len()),
            (8, 1, 1)
        );
        let px = &dec.levels[0][0];
        assert_eq!(&px[0..8], &[0x00, 0xF8, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&px[8..16], &[0xE0, 0x07, 0, 0, 0x55, 0x55, 0x55, 0x55]);
    }
}
