use std::path::Path;

use crate::platform::unix::map_file;

const SYSTEM_FONTS: &str = "/System/Library/Fonts";

/// SF (SFNS.ttf) at 400 / 600 / 700 of its variable `wght` axis and its smallest optical size.
pub(crate) fn system_fonts() -> Result<[egui::FontData; 3], String> {
    let path = Path::new(SYSTEM_FONTS).join("SFNS.ttf");
    let blob = map_file(&path).ok_or_else(|| format!("{}: not readable", path.display()))?;
    let at = |weight: f32| {
        let coords = egui::epaint::text::VariationCoords::new([(b"wght", weight), (b"opsz", 17.0)]);
        egui::FontData::from_blob(blob.clone(), 0).tweak(egui::FontTweak {
            coords,
            ..Default::default()
        })
    };
    Ok([at(400.0), at(600.0), at(700.0)])
}

/// Each one that exists, read from the system at run time, never shipped (their licences). STIX Two Math covers the
/// Mathematical Alphanumeric Symbols (U+1D400-1D7FF); PingFang is not in /System/Library/Fonts on macOS 27.
pub(crate) fn fallback_fonts() -> Vec<(&'static str, egui::FontData)> {
    let dir = Path::new(SYSTEM_FONTS);
    let mut out = Vec::new();
    for (name, file, index) in [
        ("cjk-zh", "Hiragino Sans GB.ttc", 0u32),
        ("cjk-ja", "ヒラギノ角ゴシック W3.ttc", 0),
        ("cjk-ko", "AppleSDGothicNeo.ttc", 0),
        ("symbols", "Apple Symbols.ttf", 0),
        ("math", "Supplemental/STIXTwoMath.otf", 0),
    ] {
        if let Some(blob) = map_file(&dir.join(file)) {
            out.push((name, egui::FontData::from_blob(blob, index)));
        }
    }
    if !out.iter().any(|f| f.0.starts_with("cjk")) {
        eprintln!("the UI: no CJK font in {SYSTEM_FONTS} (Hiragino Sans GB.ttc, ヒラギノ角ゴシック W3.ttc, AppleSDGothicNeo.ttc): Chinese / Japanese / Korean text shows boxes");
    }
    out
}

/// The chain on this Mac's fonts (`cargo test -p bsr-app --release -- --ignored --nocapture mac_fallback_chain`): the
/// fullwidth forms and the Mathematical Alphanumeric Symbols drawn by a face, and what the "math" face costs (egui
/// builds a face when text first needs it).
#[cfg(test)]
mod tests {
    use crate::ui::style::{definitions, font, Weight};
    use egui::epaint::text::{Fonts, TextOptions};
    use egui::Color32;

    #[test]
    #[ignore]
    fn mac_fallback_chain() {
        let id = font(13.0, Weight::Bold);
        let line = "EVIL SIMON: \u{1D479}\u{1D46C}\u{1D469}\u{1D476}\u{1D479}\u{1D475} \u{FF30}\u{FF21}\u{FF30}\u{FF25}\u{FF32}\u{FF23}\u{FF35}\u{FF34}\u{FF33}";
        for round in 0..6 {
            let with_math = round % 2 == 1;
            let started = std::time::Instant::now();
            let (mut font_definitions, _) = definitions().expect("the system's fonts");
            if !with_math {
                font_definitions.font_data.remove("math");
                for chain in font_definitions.families.values_mut() {
                    chain.retain(|n| n != "math");
                }
            }
            let load = started.elapsed().as_secs_f64() * 1e3;
            let mut fonts = Fonts::new(TextOptions::default(), font_definitions);
            let mut view = fonts.with_pixels_per_point(2.0);
            let started = std::time::Instant::now();
            view.layout_no_wrap("Beat Saber Replayer".into(), id.clone(), Color32::WHITE);
            let plain = started.elapsed().as_secs_f64() * 1e3;
            let started = std::time::Instant::now();
            let galley = view.layout_no_wrap(line.into(), id.clone(), Color32::WHITE);
            let through = started.elapsed().as_secs_f64() * 1e3;
            let drawn = |c: char| {
                galley
                    .rows
                    .iter()
                    .flat_map(|r| r.row.glyphs.iter())
                    .filter(|g| g.chr == c)
                    .all(|g| !g.uv_rect.is_nothing())
            };
            let (math, wide) = (
                view.has_glyph(&id, '\u{1D479}') && drawn('\u{1D479}'),
                view.has_glyph(&id, '\u{FF30}') && drawn('\u{FF30}'),
            );
            println!(
                "{}",
                serde_json::json!({"round": round, "math face": with_math, "definitions ms": load, "first plain line ms": plain, "first fall-through line ms": through, "U+1D479 drawn": math, "U+FF30 drawn": wide})
            );
            assert!(wide);
            assert_eq!(math, with_math);
        }
    }
}
