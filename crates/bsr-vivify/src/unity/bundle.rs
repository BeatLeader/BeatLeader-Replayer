//! UnityFS: header and blocks info big-endian.

use crate::unity::reader::Reader;
use crate::Error;

#[derive(Debug, Clone)]
pub struct BundleHeader {
    pub signature: String,
    pub format_version: u32,
    pub unity_version: String,
    pub unity_revision: String,
    pub size: i64,
    pub flags: u32,
}

#[derive(Debug, Clone)]
pub struct BlockInfo {
    pub uncompressed: u32,
    pub compressed: u32,
    pub flags: u16,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub offset: i64,
    pub size: i64,
    pub flags: u32,
    pub path: String,
}

pub struct Bundle {
    pub header: BundleHeader,
    pub blocks: Vec<BlockInfo>,
    pub nodes: Vec<Node>,
    pub data: Vec<u8>,
    /// the CRC of `data` is then the bundle's
    pub complete: bool,
    pub blocks_at: usize,
    resume: Option<(usize, usize, usize, crate::unity::lzma::Decoder)>,
}

pub fn compression_name(flags: u32) -> &'static str {
    match flags & 0x3f {
        0 => "none",
        1 => "lzma",
        2 => "lz4",
        3 => "lz4hc",
        4 => "lzham",
        _ => "unknown",
    }
}

fn decompress(kind: u32, src: &[u8], out_len: usize, need: usize) -> Result<Vec<u8>, Error> {
    match kind {
        0 => Ok(src.to_vec()),
        // Unity's LZMA block: 5 property bytes + the raw stream, no size field (the size is in the
        // blocks info)
        1 => crate::unity::lzma::decode(src, out_len, need),
        2 | 3 => {
            let mut out = vec![0u8; out_len];
            let n = lz4_flex::block::decompress_into(src, &mut out)
                .map_err(|e| Error::Format(format!("lz4: {e}")))?;
            if n != out_len {
                return Err(Error::Format(format!("lz4: {n} bytes, expected {out_len}")));
            }
            Ok(out)
        }
        k => Err(Error::Format(format!("unsupported compression {k}"))),
    }
}

fn unity_at_least(revision: &str, major: u32, minor: u32) -> bool {
    let mut it = revision
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty());
    let a: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let b: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (a, b) >= (major, minor)
}

impl Bundle {
    pub fn parse(bytes: &[u8]) -> Result<Bundle, Error> {
        Bundle::parse_nodes(bytes, &|_| true)
    }

    pub fn parse_nodes(bytes: &[u8], keep: &dyn Fn(&Node) -> bool) -> Result<Bundle, Error> {
        Self::parse_nodes_limited(bytes, keep, usize::MAX)
    }

    pub fn parse_nodes_limited(
        bytes: &[u8],
        keep: &dyn Fn(&Node) -> bool,
        limit: usize,
    ) -> Result<Bundle, Error> {
        let mut r = Reader::new(bytes, true);
        let signature = r.cstr()?;
        if signature != "UnityFS" {
            return Err(Error::Format(format!(
                "not a UnityFS bundle: {signature:?}"
            )));
        }
        let format_version = r.u32()?;
        let unity_version = r.cstr()?;
        let unity_revision = r.cstr()?;
        let size = r.i64()?;
        let compressed_info = r.u32()? as usize;
        let uncompressed_info = r.u32()? as usize;
        let flags = r.u32()?;
        if uncompressed_info > limit {
            return Err(Error::Format(
                "bundle directory exceeds decode limit".into(),
            ));
        }
        let header = BundleHeader {
            signature,
            format_version,
            unity_version,
            unity_revision,
            size,
            flags,
        };

        if format_version >= 7 {
            r.align(16);
        } else if unity_at_least(&header.unity_revision, 2019, 4) && flags & 0x40 == 0 {
            // 2019.4+ writers pad to 16 even with format 6: skip the padding only when it is zeros
            let pre = r.pos;
            let pad = (16 - pre % 16) % 16;
            if bytes.len() >= pre + pad && bytes[pre..pre + pad].iter().all(|&b| b == 0) {
                r.pos = pre + pad;
            }
        }

        let info_raw = if flags & 0x80 != 0 {
            let start = (size as usize)
                .checked_sub(compressed_info)
                .ok_or(Error::Eof)?;
            bytes
                .get(start..start + compressed_info)
                .ok_or(Error::Eof)?
        } else {
            r.bytes(compressed_info)?
        };
        let info = decompress(flags & 0x3f, info_raw, uncompressed_info, usize::MAX)?;
        let mut ir = Reader::new(&info, true);
        ir.skip(16)?; // uncompressed data hash
        let block_count = ir.i32()?;
        if block_count < 0 || block_count as usize > info.len() / 10 {
            return Err(Error::Format("invalid bundle block count".into()));
        }
        let mut blocks = Vec::with_capacity(block_count as usize);
        for _ in 0..block_count {
            blocks.push(BlockInfo {
                uncompressed: ir.u32()?,
                compressed: ir.u32()?,
                flags: ir.u16()?,
            });
        }
        let node_count = ir.i32()?;
        if node_count < 0 || node_count as usize > info.len() / 21 {
            return Err(Error::Format("invalid bundle node count".into()));
        }
        let mut nodes = Vec::with_capacity(node_count as usize);
        for _ in 0..node_count {
            nodes.push(Node {
                offset: ir.i64()?,
                size: ir.i64()?,
                flags: ir.u32()?,
                path: ir.cstr()?,
            });
        }
        if flags & 0x200 != 0 {
            r.align(16);
        }

        let total = blocks
            .iter()
            .try_fold(0usize, |n, b| n.checked_add(b.uncompressed as usize))
            .ok_or_else(|| Error::Format("bundle size overflow".into()))?;
        if total > limit {
            return Err(Error::Format("bundle exceeds decode limit".into()));
        }
        let prefix = nodes
            .iter()
            .filter(|n| keep(n))
            .map(|n| (n.offset.max(0) + n.size.max(0)) as usize)
            .max()
            .unwrap_or(0)
            .min(total);
        let mut data = Vec::with_capacity(prefix);
        let blocks_at = r.pos;
        let mut at = 0usize;
        let mut resume = None;
        for (bi, b) in blocks.iter().enumerate() {
            if at >= prefix {
                break;
            }
            let src_at = r.pos;
            let src = r.bytes(b.compressed as usize)?;
            let ulen = b.uncompressed as usize;
            if b.flags & 0x3f == 1 && prefix - at < ulen {
                let start = data.len();
                data.resize(start + ulen, 0);
                let mut dec = crate::unity::lzma::Decoder::new(src)?;
                dec.run(src, &mut data[start..], prefix - at)?;
                data.truncate(start + dec.pos());
                resume = Some((bi, start, src_at, dec));
                break;
            }
            let out = decompress((b.flags & 0x3f) as u32, src, ulen, prefix - at)?;
            at += ulen;
            data.extend_from_slice(&out);
        }
        let complete = data.len() == total;
        Ok(Bundle {
            header,
            blocks,
            nodes,
            data,
            complete,
            blocks_at,
            resume,
        })
    }

    pub fn serialized_file(name: &str, bytes: &[u8]) -> Bundle {
        Bundle {
            header: BundleHeader {
                signature: String::new(),
                format_version: 0,
                unity_version: String::new(),
                unity_revision: String::new(),
                size: bytes.len() as i64,
                flags: 0,
            },
            blocks: Vec::new(),
            nodes: vec![Node {
                offset: 0,
                size: bytes.len() as i64,
                flags: 4,
                path: name.to_string(),
            }],
            data: bytes.to_vec(),
            complete: true,
            blocks_at: 0,
            resume: None,
        }
    }

    pub fn complete_from(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.complete {
            return Ok(());
        }
        let Some((bi, start, src_at, mut dec)) = self.resume.take() else {
            return Err(Error::Format("the bundle's decode cannot go on".into()));
        };
        let b = &self.blocks[bi];
        let (ulen, clen) = (b.uncompressed as usize, b.compressed as usize);
        let src = bytes.get(src_at..src_at + clen).ok_or(Error::Eof)?;
        self.data.resize(start + ulen, 0);
        dec.run(src, &mut self.data[start..], usize::MAX)?;
        let mut at = src_at + clen;
        for b in &self.blocks[bi + 1..] {
            let src = bytes
                .get(at..at + b.compressed as usize)
                .ok_or(Error::Eof)?;
            let out = decompress(
                (b.flags & 0x3f) as u32,
                src,
                b.uncompressed as usize,
                usize::MAX,
            )?;
            self.data.extend_from_slice(&out);
            at += b.compressed as usize;
        }
        let total: usize = self.blocks.iter().map(|b| b.uncompressed as usize).sum();
        self.complete = self.data.len() == total;
        Ok(())
    }

    pub fn node_data(&self, node: &Node) -> &[u8] {
        let s = node.offset.max(0) as usize;
        let e = (s + node.size.max(0) as usize).min(self.data.len());
        &self.data[s.min(e)..e]
    }

    pub fn resource(&self, path: &str) -> Option<&[u8]> {
        let name = path.rsplit('/').next().unwrap_or(path);
        self.nodes
            .iter()
            .find(|n| n.path == name || n.path.ends_with(name))
            .map(|n| self.node_data(n))
    }

    pub fn compression_summary(&self) -> String {
        let mut kinds: Vec<&str> = self
            .blocks
            .iter()
            .map(|b| compression_name(b.flags as u32))
            .collect();
        kinds.sort();
        kinds.dedup();
        format!(
            "info {} blocks {} x {}",
            compression_name(self.header.flags),
            self.blocks.len(),
            kinds.join("+")
        )
    }
}
