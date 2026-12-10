//! Corpus test: `--ignored`, BSR_VIVIFY_BUNDLES = Windows bundles separated by ';', each with its
//! bundleAndroid2021.vivify beside it, if any.

use std::path::Path;

use bsr_vivify::pack::{Pack, Request};
use bsr_vivify::shader::{glsl, literals};
use bsr_vivify::{class, AssetBundle};

const OUT_OF_RANGE: &str = "#ifdef VERTEX
#version 300 es

in highp vec4 in_POSITION0;
void main()
{
    gl_Position = in_POSITION0 * 1e20;
    return;
}

#endif
#ifdef FRAGMENT
#version 300 es

precision highp float;
layout(location = 0) out highp vec4 SV_Target0;
void main()
{
    SV_Target0 = vec4(3.4028235e38, -1e30, 0.5, 1.0);
    return;
}

#endif
";

#[test]
fn gles3_out_of_range_literals_are_written_for_safari26() {
    let c = glsl::convert_gles3(OUT_OF_RANGE).expect("converts");
    for wgsl in [&c.vertex_wgsl, &c.fragment_wgsl] {
        assert!(literals::rejected(wgsl).is_empty(), "{wgsl}");
    }
    assert!(c.vertex_wgsl.contains("1e20f"), "{}", c.vertex_wgsl);
    for literal in ["3.4028234663852886e38f", "-1e30f"] {
        assert!(c.fragment_wgsl.contains(literal), "{}", c.fragment_wgsl);
    }
}

#[test]
#[ignore]
fn corpus_packs_hold_no_safari26_rejected_literals() {
    let paths = std::env::var("BSR_VIVIFY_BUNDLES").expect("BSR_VIVIFY_BUNDLES");
    let mut failures = Vec::new();
    let mut modules = 0;
    for path in paths.split(';').filter(|p| !p.is_empty()) {
        let windows = std::fs::read(path).expect("bundle");
        let android =
            std::fs::read(Path::new(path).with_file_name("bundleAndroid2021.vivify")).ok();
        let bundle = AssetBundle::parse(&windows).expect("parse");
        let names = |class_id| -> Vec<String> {
            bundle
                .container
                .iter()
                .filter(|(_, file, path_id)| bundle.class_of((*file, *path_id)) == class_id)
                .map(|(name, _, _)| name.clone())
                .collect()
        };
        let everything = Request {
            prefabs: names(class::GAME_OBJECT),
            materials: names(class::MATERIAL),
            ..Default::default()
        };
        let shader_paths: &[Option<&str>] = if android.is_some() {
            &[None, Some("glsl")]
        } else {
            &[None]
        };
        for &shaders in shader_paths {
            let request = Request {
                shaders: shaders.map(str::to_string),
                ..everything.clone()
            };
            let bytes =
                bsr_vivify::convert::convert(&windows, android.as_deref(), &request, &|| 0.0)
                    .expect("convert");
            let mut pack = Pack::from_vec(bytes).expect("pack");
            pack.load_section("programs").expect("programs");
            let mut rejected = 0;
            for program in &pack.tables.programs {
                let (vertex, fragment) = pack.wgsl(program);
                for wgsl in [vertex, fragment, pack.compute_wgsl(program)] {
                    modules += usize::from(!wgsl.is_empty());
                    let bad = literals::rejected(wgsl);
                    rejected += bad.len();
                    if !bad.is_empty() {
                        failures.push(format!("{path} {shaders:?} {}: {bad:?}", program.shader));
                    }
                }
            }
            println!(
                "{path} {shaders:?}: {} programs, {rejected} rejected literals",
                pack.tables.programs.len()
            );
        }
    }
    println!("{modules} modules checked");
    assert!(modules > 0);
    assert!(
        failures.is_empty(),
        "{} modules with rejected literals:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
