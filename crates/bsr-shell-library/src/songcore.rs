//! A map's SongCore hash (web/customlevels.js computeCustomLevelHash), as BeatSaver and BeatLeader key maps: SHA-1 over
//! Info.dat, then each file it names, in lowercase hex. SHA-1 is here because the lock has no SHA-1 crate.

use bsr_shell_core::json::Json;

/// The hashed files after Info.dat, in order (v4: the audio data, then each difficulty's beatmap and lightshow).
pub fn hash_input_files(info: &Json) -> Vec<String> {
    let s = |v: Option<&Json>| v.and_then(Json::as_str).filter(|t| !t.is_empty()).map(str::to_owned);
    if info.get("version").and_then(Json::as_str).is_some_and(|v| v.starts_with('4')) {
        let mut out = Vec::new();
        if let Some(a) = s(info.get("audio").and_then(|a| a.get("audioDataFilename"))) {
            out.push(a);
        }
        for d in info.get("difficultyBeatmaps").and_then(Json::as_array).unwrap_or(&[]) {
            out.extend(s(d.get("beatmapDataFilename")));
            out.extend(s(d.get("lightshowDataFilename")));
        }
        return out;
    }
    let mut out = Vec::new();
    for set in info.get("_difficultyBeatmapSets").and_then(Json::as_array).unwrap_or(&[]) {
        for d in set.get("_difficultyBeatmaps").and_then(Json::as_array).unwrap_or(&[]) {
            out.extend(s(d.get("_beatmapFilename")));
        }
    }
    out
}

/// `read`: a file by its name in Info.dat; a missing one is skipped, as the page skips it.
pub fn level_hash(info_bytes: &[u8], read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Option<String> {
    let text = String::from_utf8_lossy(info_bytes);
    let info = bsr_shell_core::json::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let mut h = Sha1::new();
    h.update(info_bytes);
    for name in hash_input_files(&info) {
        if let Some(b) = read(&name) {
            h.update(&b);
        }
    }
    Some(h.hex())
}

/// SHA-1 (FIPS 180-4).
pub struct Sha1 {
    state: [u32; 5],
    buf: Vec<u8>,
    len: u64,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1 {
    pub fn new() -> Sha1 {
        Sha1 { state: [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0], buf: Vec::with_capacity(64), len: 0 }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.buf.is_empty() {
            let take = (64 - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == 64 {
                let block: [u8; 64] = self.buf[..].try_into().unwrap();
                self.block(&block);
                self.buf.clear();
            }
        }
        while data.len() >= 64 {
            self.block(data[..64].try_into().unwrap());
            data = &data[64..];
        }
        self.buf.extend_from_slice(data);
    }

    fn block(&mut self, b: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut bb, mut c, mut d, mut e] = self.state;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((bb & c) | (!bb & d), 0x5A82_7999),
                20..=39 => (bb ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((bb & c) | (bb & d) | (c & d), 0x8F1B_BCDC),
                _ => (bb ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = bb.rotate_left(30);
            bb = a;
            a = t;
        }
        for (s, v) in self.state.iter_mut().zip([a, bb, c, d, e]) {
            *s = s.wrapping_add(v);
        }
    }

    pub fn finish(mut self) -> [u8; 20] {
        let bits = self.len.wrapping_mul(8);
        let mut tail = std::mem::take(&mut self.buf);
        tail.push(0x80);
        while tail.len() % 64 != 56 {
            tail.push(0);
        }
        tail.extend_from_slice(&bits.to_be_bytes());
        for chunk in tail.chunks_exact(64) {
            self.block(chunk.try_into().unwrap());
        }
        let mut out = [0u8; 20];
        for (i, s) in self.state.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&s.to_be_bytes());
        }
        out
    }

    pub fn hex(self) -> String {
        self.finish().iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Sha1;

    fn sha(parts: &[&[u8]]) -> String {
        let mut h = Sha1::new();
        for p in parts {
            h.update(p);
        }
        h.hex()
    }

    #[test]
    fn fips_vectors() {
        assert_eq!(sha(&[b""]), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha(&[b"abc"]), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha(&[b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"]), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        assert_eq!(sha(&[b"abcdbcdecdefdefgefgh", b"fghighijhijkijkljklmklmnlmnomnopnopq"]), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        let million = vec![b'a'; 1_000_000];
        assert_eq!(sha(&[&million]), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
    }
}
