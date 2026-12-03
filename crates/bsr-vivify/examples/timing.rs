//! A bundle's load times (best of 3): the block stream with this crate's LZMA decoder against lzma-rs (the bytes must
//! be equal), the prefixes the viewer decodes, the AssetBundle parses, the resumed decode: `--example timing --
//! <bundle> [...]`.
use bsr_vivify::{bundle::Bundle, AssetBundle};

fn best(mut f: impl FnMut()) -> f64 {
    let mut b = f64::MAX;
    for _ in 0..3 {
        let t = std::time::Instant::now();
        f();
        b = b.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    b
}

fn lzma_rs_stream(bytes: &[u8]) -> Vec<u8> {
    // the same block walk as Bundle::parse, through lzma-rs
    let b = Bundle::parse_nodes(bytes, &|_| false).unwrap();
    let mut at = b.blocks_at;
    let mut out = Vec::new();
    for blk in &b.blocks {
        let src = &bytes[at..at + blk.compressed as usize];
        at += blk.compressed as usize;
        match blk.flags & 0x3f {
            1 => {
                let opts = lzma_rs::decompress::Options {
                    unpacked_size: lzma_rs::decompress::UnpackedSize::UseProvided(Some(blk.uncompressed as u64)),
                    memlimit: None,
                    allow_incomplete: false,
                };
                lzma_rs::lzma_decompress_with_options(&mut std::io::Cursor::new(src), &mut out, &opts).unwrap();
            }
            2 | 3 => {
                let mut o = vec![0u8; blk.uncompressed as usize];
                lz4_flex::block::decompress_into(src, &mut o).unwrap();
                out.extend_from_slice(&o);
            }
            _ => out.extend_from_slice(src),
        }
    }
    out
}

fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).unwrap();
        let mut whole = Vec::new();
        let t_mine = best(|| whole = Bundle::parse(&bytes).unwrap().data);
        let mut reference = Vec::new();
        let t_ref = best(|| reference = lzma_rs_stream(&bytes));
        let mut prefix = (0, 0);
        let t_win = best(|| {
            let b = Bundle::parse_nodes(&bytes, &bsr_vivify::keep_drawable).unwrap();
            prefix.0 = b.data.len();
        });
        let t_and = best(|| {
            let b = Bundle::parse_nodes(&bytes, &bsr_vivify::keep_serialized).unwrap();
            prefix.1 = b.data.len();
        });
        let p_win = best(|| {
            AssetBundle::parse_nodes(&bytes, &bsr_vivify::keep_drawable).unwrap();
        });
        let p_and = best(|| {
            AssetBundle::parse_nodes(&bytes, &bsr_vivify::keep_serialized).unwrap();
        });
        // a video's bytes: the Windows prefix's decode resumed to the end, against decoding the whole bundle again
        let mut resumed = Vec::new();
        let t_resume = best(|| {
            let mut b = Bundle::parse_nodes(&bytes, &bsr_vivify::keep_drawable).unwrap();
            let t = std::time::Instant::now();
            b.complete_from(&bytes).unwrap();
            resumed = b.data;
            println!("  complete_from alone {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        });
        println!(
            "{path}: {} -> {} bytes, crc32 {} | equal to lzma-rs {} | whole: mine {t_mine:.0} ms, lzma-rs {t_ref:.0} ms | prefix windows {} B {t_win:.0} ms, android {} B {t_and:.0} ms | AssetBundle windows {p_win:.0} ms, android {p_and:.0} ms | prefix + resume to the end {t_resume:.0} ms (equal to the whole {}): the video's extra decode {:.0} ms, was {t_mine:.0} ms",
            bytes.len(),
            whole.len(),
            bsr_vivify::crc32(&whole),
            whole == reference,
            prefix.0,
            prefix.1,
            resumed == whole,
            t_resume - t_win
        );
    }
}
