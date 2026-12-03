//! A raw LZMA decoder for Unity's LZMA storage blocks (5 property bytes, then the range-coded stream; the unpacked size
//! comes from the bundle's blocks info), written from the LZMA SDK specification (LzmaSpec.cpp, public domain):
//! - the output is the dictionary (one flat buffer of the block's known size), 2-3x faster than lzma-rs;
//! - decoding can stop once a prefix is out ([`decode`] `need`) and go on later ([`Decoder`]): a bundle's last nodes
//!   are often never needed, and LZMA has no random access.

use crate::Error;

const PROB_BITS: u32 = 11;
const PROB_INIT: u16 = 1 << (PROB_BITS - 1);
const MOVE_BITS: u32 = 5;
const TOP: u32 = 1 << 24;
const STATES: usize = 12;
const POS_BITS_MAX: usize = 4;
const LEN_TO_POS_STATES: usize = 4;
const END_POS_MODEL_INDEX: u32 = 14;
const FULL_DISTANCES: usize = 1 << (END_POS_MODEL_INDEX >> 1);
const ALIGN_BITS: u32 = 4;
const MATCH_MIN_LEN: usize = 2;

struct Range<'a> {
    range: u32,
    code: u32,
    data: &'a [u8],
    pos: usize,
}

impl<'a> Range<'a> {
    fn new(data: &'a [u8]) -> Result<Range<'a>, Error> {
        if data.len() < 5 || data[0] != 0 {
            return Err(Error::Format("lzma: bad range coder start".into()));
        }
        let code = u32::from_be_bytes([data[1], data[2], data[3], data[4]]);
        if code == u32::MAX {
            return Err(Error::Format("lzma: corrupted stream".into()));
        }
        Ok(Range { range: u32::MAX, code, data, pos: 5 })
    }

    #[inline(always)]
    fn byte(&mut self) -> u8 {
        // past the end: zeros (a truncated stream shows as a corrupted one later, never a panic)
        let b = self.data.get(self.pos).copied().unwrap_or(0);
        self.pos += 1;
        b
    }

    #[inline(always)]
    fn normalize(&mut self) {
        if self.range < TOP {
            self.range <<= 8;
            self.code = (self.code << 8) | self.byte() as u32;
        }
    }

    #[inline(always)]
    fn bit(&mut self, p: &mut u16) -> u32 {
        let v = *p as u32;
        let bound = (self.range >> PROB_BITS) * v;
        let bit = if self.code < bound {
            *p = (v + (((1 << PROB_BITS) - v) >> MOVE_BITS)) as u16;
            self.range = bound;
            0
        } else {
            *p = (v - (v >> MOVE_BITS)) as u16;
            self.code -= bound;
            self.range -= bound;
            1
        };
        self.normalize();
        bit
    }

    fn direct(&mut self, bits: u32) -> u32 {
        let mut res = 0u32;
        for _ in 0..bits {
            self.range >>= 1;
            self.code = self.code.wrapping_sub(self.range);
            let t = 0u32.wrapping_sub(self.code >> 31);
            self.code = self.code.wrapping_add(self.range & t);
            self.normalize();
            res = (res << 1).wrapping_add(t.wrapping_add(1));
        }
        res
    }

    #[inline(always)]
    fn tree(&mut self, probs: &mut [u16], bits: u32) -> u32 {
        let mut m = 1usize;
        for _ in 0..bits {
            m = (m << 1) + self.bit(&mut probs[m]) as usize;
        }
        (m - (1 << bits)) as u32
    }

    #[inline(always)]
    fn reverse(&mut self, probs: &mut [u16], bits: u32) -> u32 {
        let mut m = 1usize;
        let mut sym = 0u32;
        for i in 0..bits {
            let b = self.bit(&mut probs[m]);
            m = (m << 1) + b as usize;
            sym |= b << i;
        }
        sym
    }
}

struct LenDecoder {
    choice: u16,
    choice2: u16,
    low: [[u16; 8]; 1 << POS_BITS_MAX],
    mid: [[u16; 8]; 1 << POS_BITS_MAX],
    high: [u16; 256],
}

impl LenDecoder {
    fn new() -> LenDecoder {
        LenDecoder { choice: PROB_INIT, choice2: PROB_INIT, low: [[PROB_INIT; 8]; 16], mid: [[PROB_INIT; 8]; 16], high: [PROB_INIT; 256] }
    }

    fn decode(&mut self, rc: &mut Range, pos_state: usize) -> usize {
        if rc.bit(&mut self.choice) == 0 {
            return rc.tree(&mut self.low[pos_state], 3) as usize;
        }
        if rc.bit(&mut self.choice2) == 0 {
            return 8 + rc.tree(&mut self.mid[pos_state], 3) as usize;
        }
        16 + rc.tree(&mut self.high, 8) as usize
    }
}

/// Decodes a Unity LZMA block (`src` = 5 property bytes + the stream) whose unpacked size is `out_len`, stopping once
/// at least `need` bytes are out (`need >= out_len`: the whole block). The result is `need.min(out_len)` bytes or more
/// (a match crossing `need` is completed), never more than `out_len`.
pub fn decode(src: &[u8], out_len: usize, need: usize) -> Result<Vec<u8>, Error> {
    let mut out = vec![0u8; out_len];
    let mut d = Decoder::new(src)?;
    d.run(src, &mut out, need)?;
    out.truncate(d.pos());
    Ok(out)
}

/// An LZMA block's decoder that can stop and go on later without decoding the prefix again. The output (the
/// dictionary) is the caller's buffer of the block's unpacked size, handed to every [`Decoder::run`].
pub struct Decoder {
    lc: u32,
    pb_mask: usize,
    lp_mask: usize,
    pos: usize,
    started: bool,
    /// the first failed run's error (an end marker before the output's end, corrupt data): every later run that needs
    /// more output returns it
    failed: Option<String>,
    range: u32,
    code: u32,
    src_pos: usize,
    literal: Vec<u16>,
    pos_slot: [[u16; 1 << 6]; LEN_TO_POS_STATES],
    pos_decoders: [u16; 1 + FULL_DISTANCES - END_POS_MODEL_INDEX as usize],
    align: [u16; 1 << ALIGN_BITS],
    is_match: [u16; STATES << POS_BITS_MAX],
    is_rep: [u16; STATES],
    is_rep_g0: [u16; STATES],
    is_rep_g1: [u16; STATES],
    is_rep_g2: [u16; STATES],
    is_rep0_long: [u16; STATES << POS_BITS_MAX],
    len_dec: Box<LenDecoder>,
    rep_len_dec: Box<LenDecoder>,
    state: usize,
    reps: [usize; 4],
}

impl Decoder {
    /// `src`: 5 property bytes + the stream.
    pub fn new(src: &[u8]) -> Result<Decoder, Error> {
        if src.len() < 5 {
            return Err(Error::Format("lzma block too short".into()));
        }
        let mut d = src[0] as u32;
        if d >= 9 * 5 * 5 {
            return Err(Error::Format("lzma: bad properties".into()));
        }
        let lc = d % 9;
        d /= 9;
        let lp = d % 5;
        let pb = d / 5;
        Ok(Decoder {
            lc,
            pb_mask: (1usize << pb) - 1,
            lp_mask: (1usize << lp) - 1,
            pos: 0,
            started: false,
            failed: None,
            range: 0,
            code: 0,
            src_pos: 0,
            literal: vec![PROB_INIT; 0x300 << (lc + lp)],
            pos_slot: [[PROB_INIT; 1 << 6]; LEN_TO_POS_STATES],
            pos_decoders: [PROB_INIT; 1 + FULL_DISTANCES - END_POS_MODEL_INDEX as usize],
            align: [PROB_INIT; 1 << ALIGN_BITS],
            is_match: [PROB_INIT; STATES << POS_BITS_MAX],
            is_rep: [PROB_INIT; STATES],
            is_rep_g0: [PROB_INIT; STATES],
            is_rep_g1: [PROB_INIT; STATES],
            is_rep_g2: [PROB_INIT; STATES],
            is_rep0_long: [PROB_INIT; STATES << POS_BITS_MAX],
            len_dec: Box::new(LenDecoder::new()),
            rep_len_dec: Box::new(LenDecoder::new()),
            state: 0,
            reps: [0; 4],
        })
    }

    /// Bytes decoded so far.
    pub fn pos(&self) -> usize {
        self.pos
    }

    /// Decodes on into `out` (the block's whole unpacked size; the bytes before [`Decoder::pos`] are the earlier runs'
    /// output, untouched) until at least `need` bytes are out (a match crossing it is completed) or the block ends.
    pub fn run(&mut self, src: &[u8], out: &mut [u8], need: usize) -> Result<(), Error> {
        let stop = need.min(out.len());
        if self.pos >= stop {
            return Ok(());
        }
        if let Some(e) = &self.failed {
            return Err(Error::Format(e.clone()));
        }
        let result = self.resume(src, out, stop);
        if let Err(e) = &result {
            self.failed = Some(e.to_string());
        }
        result
    }

    fn resume(&mut self, src: &[u8], out: &mut [u8], stop: usize) -> Result<(), Error> {
        let mut rc = if self.started {
            Range { range: self.range, code: self.code, data: &src[5..], pos: self.src_pos }
        } else {
            let rc = Range::new(&src[5..])?;
            self.started = true;
            rc
        };
        let result = self.run_inner(&mut rc, out, stop);
        self.range = rc.range;
        self.code = rc.code;
        self.src_pos = rc.pos;
        result
    }

    fn run_inner(&mut self, rc: &mut Range, out: &mut [u8], stop: usize) -> Result<(), Error> {
        let out_len = out.len();
        let Decoder { lc, pb_mask, lp_mask, pos: self_pos, literal, pos_slot, pos_decoders, align, is_match, is_rep, is_rep_g0, is_rep_g1, is_rep_g2, is_rep0_long, len_dec, rep_len_dec, state: self_state, reps, .. } = self;
        let (lc, pb_mask, lp_mask) = (*lc, *pb_mask, *lp_mask);
        let mut pos = *self_pos;
        let mut state = *self_state;
        let [mut rep0, mut rep1, mut rep2, mut rep3] = *reps;
        let mut corrupt: Option<String> = None;
        while pos < stop {
            let pos_state = pos & pb_mask;
            if rc.bit(&mut is_match[(state << POS_BITS_MAX) + pos_state]) == 0 {
                let prev = if pos > 0 { out[pos - 1] as usize } else { 0 };
                let lit_state = ((pos & lp_mask) << lc) + (prev >> (8 - lc));
                let probs = &mut literal[0x300 * lit_state..0x300 * lit_state + 0x300];
                let mut symbol = 1usize;
                if state >= 7 {
                    let mut match_byte = out[pos - rep0 - 1] as usize;
                    while symbol < 0x100 {
                        let match_bit = (match_byte >> 7) & 1;
                        match_byte <<= 1;
                        let bit = rc.bit(&mut probs[((1 + match_bit) << 8) + symbol]) as usize;
                        symbol = (symbol << 1) | bit;
                        if match_bit != bit {
                            break;
                        }
                    }
                }
                while symbol < 0x100 {
                    symbol = (symbol << 1) | rc.bit(&mut probs[symbol]) as usize;
                }
                out[pos] = (symbol - 0x100) as u8;
                pos += 1;
                state = if state < 4 {
                    0
                } else if state < 10 {
                    state - 3
                } else {
                    state - 6
                };
                continue;
            }
            let len;
            if rc.bit(&mut is_rep[state]) != 0 {
                if pos == 0 {
                    corrupt = Some("lzma: repeat before any output".into());
                    break;
                }
                if rc.bit(&mut is_rep_g0[state]) == 0 {
                    if rc.bit(&mut is_rep0_long[(state << POS_BITS_MAX) + pos_state]) == 0 {
                        state = if state < 7 { 9 } else { 11 };
                        out[pos] = out[pos - rep0 - 1];
                        pos += 1;
                        continue;
                    }
                } else {
                    let dist;
                    if rc.bit(&mut is_rep_g1[state]) == 0 {
                        dist = rep1;
                    } else {
                        if rc.bit(&mut is_rep_g2[state]) == 0 {
                            dist = rep2;
                        } else {
                            dist = rep3;
                            rep3 = rep2;
                        }
                        rep2 = rep1;
                    }
                    rep1 = rep0;
                    rep0 = dist;
                }
                len = rep_len_dec.decode(rc, pos_state);
                state = if state < 7 { 8 } else { 11 };
            } else {
                rep3 = rep2;
                rep2 = rep1;
                rep1 = rep0;
                len = len_dec.decode(rc, pos_state);
                state = if state < 7 { 7 } else { 10 };
                let len_state = len.min(LEN_TO_POS_STATES - 1);
                let slot = rc.tree(&mut pos_slot[len_state], 6);
                let dist = if slot < 4 {
                    slot
                } else {
                    let direct = (slot >> 1) - 1;
                    let mut dist = (2 | (slot & 1)) << direct;
                    if slot < END_POS_MODEL_INDEX {
                        let base = (dist - slot) as usize;
                        dist += rc.reverse(&mut pos_decoders[base..], direct);
                    } else {
                        dist += rc.direct(direct - ALIGN_BITS) << ALIGN_BITS;
                        dist += rc.reverse(&mut align[..], ALIGN_BITS);
                    }
                    dist
                };
                if dist == u32::MAX {
                    // the end marker
                    break;
                }
                rep0 = dist as usize;
                if rep0 >= pos {
                    corrupt = Some(format!("lzma: distance {rep0} past the output ({pos})"));
                    break;
                }
            }
            let n = (len + MATCH_MIN_LEN).min(out_len - pos);
            if n == 0 {
                corrupt = Some("lzma: data past the unpacked size".into());
                break;
            }
            let from = pos - rep0 - 1;
            if rep0 + 1 >= n {
                // no overlap: one copy
                out.copy_within(from..from + n, pos);
            } else {
                for k in 0..n {
                    out[pos + k] = out[from + k];
                }
            }
            pos += n;
        }
        *self_pos = pos;
        *self_state = state;
        *reps = [rep0, rep1, rep2, rep3];
        if let Some(e) = corrupt {
            return Err(Error::Format(e));
        }
        if pos < stop {
            return Err(Error::Format(format!("lzma: ended at {pos} of {stop} bytes")));
        }
        Ok(())
    }
}
