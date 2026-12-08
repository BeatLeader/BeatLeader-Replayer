//! DXBC opcode census: `--example dxbc_ops -- <bundle>...`.
use bsr_vivify::shader::dxbc;
use bsr_vivify::shader::{self, ShaderDesc};
use bsr_vivify::{class, AssetBundle};
use std::collections::{BTreeMap, BTreeSet, HashSet};

fn op_name(op: u32) -> String {
    dxbc::OPCODE_NAMES
        .get(op as usize)
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("op{op}"))
}

fn shader_tokens(container: &[u8]) -> Option<Vec<u32>> {
    let chunks = dxbc::chunks(container).ok()?;
    let (_, body) = chunks
        .iter()
        .find(|(tag, _)| tag == b"SHDR" || tag == b"SHEX")?;
    Some(
        body.chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect(),
    )
}

fn main() {
    let mut ops: BTreeMap<String, (usize, BTreeSet<String>)> = BTreeMap::new();
    let mut programs = 0;
    let mut stages: BTreeMap<String, usize> = BTreeMap::new();
    let mut versions: BTreeMap<String, usize> = BTreeMap::new();
    let mut shaders = 0;
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("read");
        let ab = AssetBundle::parse(&bytes).expect("parse");
        for (fi, o) in ab.objects() {
            if o.class_id != class::SHADER {
                continue;
            }
            shaders += 1;
            let v = ab.read((fi, o.path_id)).unwrap();
            let desc = ShaderDesc::from_value(&v);
            let Ok(blobs) = shader::platform_blobs(&v) else {
                continue;
            };
            let Some(d3d) = blobs.iter().find(|b| b.platform == shader::PLATFORM_D3D11) else {
                continue;
            };
            let mut seen = HashSet::new();
            for (_, passes) in &desc.subshaders {
                for p in passes {
                    for var in &p.variants {
                        if var.keywords.iter().any(|k| shader::is_stereo_keyword(k))
                            || !seen.insert(var.blob_index)
                        {
                            continue;
                        }
                        let Some(raw) = d3d.entry(var.blob_index) else {
                            continue;
                        };
                        let Ok(sp) = shader::parse_subprogram(raw) else {
                            continue;
                        };
                        let Some(c) = shader::dxbc_container(&sp.code) else {
                            continue;
                        };
                        let Some(toks) = shader_tokens(c) else {
                            continue;
                        };
                        programs += 1;
                        *stages.entry(var.stage.to_string()).or_default() += 1;
                        let ver = toks[0];
                        *versions
                            .entry(format!(
                                "{}_{}_{}",
                                ["ps", "vs", "gs", "hs", "ds", "cs"]
                                    .get((ver >> 16) as usize)
                                    .unwrap_or(&"?"),
                                (ver >> 4) & 0xf,
                                ver & 0xf
                            ))
                            .or_default() += 1;
                        let mut i = 2;
                        while i < toks.len() {
                            let t = toks[i];
                            let op = t & 0x7ff;
                            let len = if op == 53 {
                                toks.get(i + 1).copied().unwrap_or(2) as usize
                            } else {
                                ((t >> 24) & 0x7f) as usize
                            };
                            let e = ops.entry(op_name(op)).or_default();
                            e.0 += 1;
                            e.1.insert(desc.name.clone());
                            i += len.max(1);
                        }
                    }
                }
            }
        }
    }
    println!("shaders {shaders}, mono D3D11 programs {programs}, stages {stages:?}, versions {versions:?}");
    let mut v: Vec<_> = ops.into_iter().collect();
    v.sort_by(|a, b| b.1 .1.len().cmp(&a.1 .1.len()));
    println!("{} distinct opcodes (count, shaders using it):", v.len());
    for (name, (n, sh)) in &v {
        println!("  {name:28} {n:8} {:4}", sh.len());
    }
}
