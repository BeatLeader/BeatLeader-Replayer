/// crnlib symbol_codec: MSB first; past the end it reads zero bits.
pub(super) struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    count: u32,
    pub(super) read: u64,
}

impl<'a> BitReader<'a> {
    pub(super) fn new(data: &'a [u8]) -> BitReader<'a> {
        BitReader {
            data,
            pos: 0,
            buf: 0,
            count: 0,
            read: 0,
        }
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

/// crnlib prefix_coding::decoder_tables: codes in order of length, then symbol.
pub(super) struct Huffman {
    first: [u32; MAX_CODE_SIZE + 1],
    count: [u32; MAX_CODE_SIZE + 1],
    offset: [u32; MAX_CODE_SIZE + 1],
    sorted: Vec<u16>,
    lookup: Vec<u32>,
    min_len: u32,
    max_len: u32,
}

impl Huffman {
    pub(super) fn new(sizes: &[u8]) -> Result<Huffman, String> {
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
        Ok(Huffman {
            first,
            count,
            offset,
            sorted,
            lookup,
            min_len,
            max_len,
        })
    }

    #[inline]
    pub(super) fn decode(&self, b: &mut BitReader) -> u32 {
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
        // a corrupt stream (crnlib asserts and returns 0)
        b.consume(self.max_len);
        0
    }
}

/// crnlib symbol_codec::decode_receive_static_data_model
pub(super) fn receive_model(b: &mut BitReader) -> Result<Option<Huffman>, String> {
    let total = b.bits(32 - MAX_SYMS.leading_zeros()) as usize;
    if total == 0 {
        return Ok(None);
    }
    const MOST_PROBABLE: [usize; 21] = [
        17, 18, 19, 20, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 16,
    ];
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
                let len = if code == 17 {
                    b.bits(3) as usize + 3
                } else {
                    b.bits(7) as usize + 11
                };
                if len > left {
                    return Err("crunch: zero run past the end".into());
                }
                ofs += len;
            }
            19 | 20 => {
                let len = if code == 19 {
                    b.bits(2) as usize + 3
                } else {
                    b.bits(6) as usize + 7
                };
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
