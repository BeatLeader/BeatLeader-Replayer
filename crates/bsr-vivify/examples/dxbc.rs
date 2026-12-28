//! A shader name part ending in '$' matches the whole name.
//! `--example dxbc -- dump <bundle> <shader name part> [<max variants>]`
//! `--example dxbc -- --types <bundle> dump <unity_builtin_extra> ...`: a player data file
//! `--example dxbc -- all [--first <reason part>] <bundle>...`
//! `--example dxbc -- wgsl|listing <bundle> <shader name part> <blob index>`
//! `--example dxbc -- tess <bundle> <shader name part> <vs> <hs> <ds> <gs or -> <ps>`
//! `--example dxbc -- grep <listing line prefix> <bundle>...`
use std::collections::BTreeMap;

use bsr_vivify::shader::dxbc::{self, Stage};
use bsr_vivify::shader::{self, ShaderDesc};
use bsr_vivify::{class, AssetBundle};

static TYPES: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn load(path: &str) -> Result<AssetBundle, bsr_vivify::Error> {
    let bytes = std::fs::read(path).expect("read");
    if bytes.starts_with(b"UnityFS\0") {
        return AssetBundle::parse(&bytes);
    }
    let types = std::fs::read(TYPES.get().expect("--types <bundle> for a player file"))
        .expect("read types");
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    AssetBundle::parse_player_file(name, &bytes, &AssetBundle::parse(&types)?)
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("--types") {
        TYPES.set(args[1].clone()).unwrap();
        args.drain(..2);
    }
    match args.first().map(|s| s.as_str()) {
        Some("dump") => dump(&args[1], &args[2], args.get(3).and_then(|s| s.parse().ok()).unwrap_or(2)),
        Some("all") => all(&args[1..]),
        Some("wgsl") => wgsl(&args[1], &args[2], args[3].parse().expect("blob index")),
        Some("listing") => listing(&args[1], &args[2], args[3].parse().expect("blob index")),
        Some("tess") => tess(&args[1], &args[2], &args[3..8]),
        Some("grep") => grep(&args[1], &args[2..]),
        _ => eprintln!("usage: dxbc dump <bundle> <shader> [n] | all <bundle>... | wgsl <bundle> <shader> <blob> | listing <bundle> <shader> <blob>"),
    }
}

fn listing(path: &str, part: &str, blob: usize) {
    let ab = load(path).expect("parse");
    programs(&ab, part, |desc, _, var, code, _| {
        if var.blob_index != blob {
            return;
        }
        println!(
            "// {} {} blob {blob} {:?}",
            desc.name, var.stage, var.keywords
        );
        match dxbc::listing(code) {
            Ok(s) => println!("{s}"),
            Err(e) => println!("error: {e}"),
        }
    });
}

fn grep(text: &str, paths: &[String]) {
    for path in paths {
        let Ok(ab) = load(path) else {
            continue;
        };
        let mut hits: BTreeMap<(String, String), usize> = BTreeMap::new();
        programs(&ab, "", |desc, _, var, code, _| {
            if let Ok(s) = dxbc::listing(code) {
                if s.lines().any(|l| l.starts_with(text)) {
                    *hits
                        .entry((desc.name.clone(), var.stage.to_string()))
                        .or_default() += 1;
                }
            }
        });
        for ((shader, stage), n) in hits {
            println!("{path}\t{shader}\t{stage}\t{n}");
        }
    }
}

fn programs(
    ab: &AssetBundle,
    part: &str,
    mut f: impl FnMut(&ShaderDesc, &shader::PassDesc, &shader::Variant, &[u8], &shader::PlatformBlob),
) {
    for (fi, o) in ab.objects() {
        if o.class_id != class::SHADER {
            continue;
        }
        let v = ab.read((fi, o.path_id)).unwrap();
        let desc = ShaderDesc::from_value(&v);
        let wanted = match part.strip_suffix('$') {
            Some(whole) => desc.name == whole,
            None => desc.name.contains(part),
        };
        if !wanted {
            continue;
        }
        let Ok(blobs) = shader::platform_blobs(&v) else {
            continue;
        };
        let Some(d3d) = blobs.iter().find(|b| b.platform == shader::PLATFORM_D3D11) else {
            continue;
        };
        for (_, passes) in &desc.subshaders {
            for p in passes {
                for var in &p.variants {
                    let Some(raw) = d3d.entry(var.blob_index) else {
                        continue;
                    };
                    let Ok(sp) = shader::parse_subprogram(raw) else {
                        continue;
                    };
                    let Some(c) = shader::dxbc_container(&sp.code) else {
                        continue;
                    };
                    f(&desc, p, var, c, d3d);
                }
            }
        }
    }
}

/// Unity 2019: inline; 2021.2+: a platform blob entry + the stage's common parameters
fn params(
    blob: &shader::PlatformBlob,
    p: &shader::PassDesc,
    var: &shader::Variant,
) -> Result<dxbc::Params, String> {
    match (&var.params, var.param_blob) {
        (Some(pv), _) => dxbc::params_2019(pv, &|i| p.name_of(i)),
        (None, Some(pb)) => dxbc::params_2021(
            blob.entry(pb).ok_or("parameter entry missing")?,
            var.common.as_deref(),
            &|i| p.name_of(i),
        ),
        (None, None) => Err("no parameters".to_string()),
    }
}

fn all(paths: &[String]) {
    let (mut ok, mut failed) = (0usize, 0usize);
    let mut reasons: BTreeMap<String, (usize, std::collections::BTreeSet<String>)> =
        BTreeMap::new();
    let (first, paths) = match paths.first().map(|s| s.as_str()) {
        Some("--first") => (Some(paths[1].clone()), &paths[2..]),
        _ => (None, paths),
    };
    let mut shown = false;
    let t0 = std::time::Instant::now();
    for path in paths {
        let ab = load(path).expect("parse");
        programs(&ab, "", |desc, p, var, code, blob| {
            if var.keywords.iter().any(|k| shader::is_stereo_keyword(k)) {
                return;
            }
            let stage = match var.stage {
                "vertex" => Stage::Vertex,
                "fragment" => Stage::Fragment,
                s => {
                    failed += 1;
                    let r = reasons.entry(format!("{s} stage")).or_default();
                    r.0 += 1;
                    r.1.insert(desc.name.clone());
                    return;
                }
            };
            let res = params(blob, p, var).and_then(|prm| dxbc::translate_alone(code, &prm, stage));
            match res {
                Ok(_) => ok += 1,
                Err(e) => {
                    failed += 1;
                    let key: String = e.lines().next().unwrap_or("").chars().take(90).collect();
                    if !shown && first.as_ref().is_some_and(|f| key.contains(f.as_str())) {
                        shown = true;
                        println!("{} {} blob {}:\n{e}", desc.name, var.stage, var.blob_index);
                    }
                    let r = reasons.entry(key).or_default();
                    r.0 += 1;
                    r.1.insert(desc.name.clone());
                }
            }
        });
    }
    println!(
        "{ok} programs translated, {failed} failed ({:.1} s)",
        t0.elapsed().as_secs_f64()
    );
    let mut v: Vec<_> = reasons.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for (r, (n, shaders)) in v.iter().take(40) {
        let names: Vec<&String> = shaders.iter().take(4).collect();
        println!("  {n:6} {r}  [{} shaders: {names:?}]", shaders.len());
    }
}

fn tess(path: &str, part: &str, blobs: &[String]) {
    let ab = load(path).expect("parse");
    let want: Vec<Option<usize>> = blobs.iter().map(|b| b.parse().ok()).collect();
    let mut got: Vec<Option<(Vec<u8>, dxbc::Params)>> = vec![None; 5];
    programs(&ab, part, |_, p, var, code, blob| {
        for (k, w) in want.iter().enumerate() {
            if *w == Some(var.blob_index) {
                got[k] = Some((code.to_vec(), params(blob, p, var).unwrap()));
            }
        }
    });
    let g = |k: usize| got[k].clone().expect("blob");
    let (vs, hs, ds, ps) = (g(0), g(1), g(2), g(4));
    let gs = got[3].clone();
    match dxbc::convert_dxbc_tess(
        &vs.0,
        &hs.0,
        &ds.0,
        gs.as_ref().map(|x| x.0.as_slice()),
        &ps.0,
        &vs.1,
        &hs.1,
        &ds.1,
        gs.as_ref().map(|x| &x.1),
        &ps.1,
    ) {
        Ok(c) => println!(
            "=== compute\n{}\n=== vertex\n{}\n=== fragment\n{}\n=== reflection {:?}",
            c.compute_wgsl, c.vertex_wgsl, c.fragment_wgsl, c.reflection.geometry
        ),
        Err(e) => println!("error: {} {}\n{}", e.stage, e.message, e.source),
    }
}

fn wgsl(path: &str, part: &str, blob: usize) {
    let ab = load(path).expect("parse");
    programs(&ab, part, |desc, p, var, code, platform| {
        if var.blob_index != blob {
            return;
        }
        let stage = if var.stage == "vertex" {
            Stage::Vertex
        } else {
            Stage::Fragment
        };
        let prm = params(platform, p, var).unwrap();
        println!(
            "// {} {} blob {blob} {:?}\n// params {prm:?}",
            desc.name, var.stage, var.keywords
        );
        match dxbc::translate_alone(code, &prm, stage) {
            Ok(w) => println!("{w}"),
            Err(e) => println!("error: {e}"),
        }
    });
}

fn dump(path: &str, part: &str, max: usize) {
    let ab = load(path).expect("parse");
    let mut n = 0;
    programs(&ab, part, |desc, p, var, c, _| {
        if n >= max {
            return;
        }
        n += 1;
        println!(
            "{} pass {:?} {} blob {} gpu {} kw {:?}",
            desc.name, p.name, var.stage, var.blob_index, var.gpu_type, var.keywords
        );
        let st = |f: &str| p.state.path(f).map_or(f64::NAN, |v| v.as_f64());
        println!(
            "   state zTest {} zWrite {} culling {} blend {} {} colMask {}",
            st("zTest.val"),
            st("zWrite.val"),
            st("culling.val"),
            st("rtBlend0.srcBlend.val"),
            st("rtBlend0.destBlend.val"),
            st("rtBlend0.colMask.val")
        );
        if let Some(pv) = &var.params {
            println!("   params {}", pv.summary(6, 40));
        }
        for (tag, body) in dxbc::chunks(c).unwrap_or_default() {
            println!(
                "   chunk {} {} bytes",
                String::from_utf8_lossy(&tag),
                body.len()
            );
            if matches!(&tag, b"ISGN" | b"OSGN" | b"OSG5" | b"ISG1" | b"OSG1") {
                for e in dxbc::signature(&tag, body).unwrap_or_default() {
                    println!(
                        "     {}{} sys {} type {} reg {} mask {:#x}",
                        e.name, e.index, e.system, e.component_type, e.register, e.mask
                    );
                }
            }
        }
    });
}
