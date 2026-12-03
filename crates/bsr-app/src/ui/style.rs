//! The page's look (web/ui.css): the `:root` tokens as egui colours, the egui style made from them, and the fonts: the
//! system's own (the page's system-ui) read at run time, never shipped, one family per weight.

use egui::{Color32, FontFamily, FontId};

/// CSS rgba(), premultiplied as egui keeps colours.
pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    let a8 = (a * 255.0 + 0.5) as u32;
    Color32::from_rgba_premultiplied(
        ((r as u32 * a8 + 127) / 255) as u8,
        ((g as u32 * a8 + 127) / 255) as u8,
        ((b as u32 * a8 + 127) / 255) as u8,
        a8 as u8,
    )
}

pub const TEXT: Color32 = Color32::from_rgb(0xf3, 0xf3, 0xf7);
pub const DIM: Color32 = rgba(255, 255, 255, 0.64);
pub const FAINT: Color32 = rgba(255, 255, 255, 0.38);
pub const ACCENT: Color32 = Color32::from_rgb(0xe8, 0x31, 0x7d);
pub const ACCENT2: Color32 = Color32::from_rgb(0x8e, 0x54, 0xe9);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0xf0, 0x47, 0x8e);
pub const ACCENT_PRESS: Color32 = Color32::from_rgb(0xcc, 0x2a, 0x6c);
pub const ACCENT_SOFT: Color32 = rgba(232, 49, 125, 0.16);
/// --glass-strong: the panels', popovers' and cards' fill.
pub const PANEL: Color32 = rgba(16, 16, 24, 0.8);
pub const GLASS: Color32 = rgba(16, 16, 24, 0.58);
pub const BORDER: Color32 = rgba(255, 255, 255, 0.09);
/// #controls::before: the bar's own layer.
pub const BAR: Color32 = rgba(8, 8, 12, 0.66);
pub const HOVER: Color32 = rgba(255, 255, 255, 0.1);
pub const RADIUS: f32 = 16.0;
pub const RADIUS_S: f32 = 10.0;
pub const GUTTER: f32 = 16.0;
pub const BAR_ROW: f32 = 52.0;
pub const TIMELINE_H: f32 = 18.0;
pub const BAR_H: f32 = BAR_ROW + TIMELINE_H;

/// The weights the page uses (400, 600 / 650, 700 / 750).
#[derive(Clone, Copy)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

pub fn font(size: f32, weight: Weight) -> FontId {
    FontId::new(
        size,
        match weight {
            Weight::Regular => FontFamily::Proportional,
            Weight::Semibold => FontFamily::Name("semibold".into()),
            Weight::Bold => FontFamily::Name("bold".into()),
        },
    )
}

/// The system font at the three weights: Segoe UI's three files on Windows; on macOS SF (SFNS.ttf) at 400 / 600 / 700 of
/// its variable `wght` axis and its smallest optical size.
fn system_fonts() -> Result<[egui::FontData; 3], String> {
    #[cfg(windows)]
    {
        let dir = std::env::var_os("WINDIR")
            .map_or_else(
                || std::path::PathBuf::from(r"C:\Windows"),
                std::path::PathBuf::from,
            )
            .join("Fonts");
        let read = |n: &str| {
            std::fs::read(dir.join(n))
                .map(egui::FontData::from_owned)
                .map_err(|e| format!("{}: {e}", dir.join(n).display()))
        };
        Ok([
            read("segoeui.ttf")?,
            read("seguisb.ttf")?,
            read("segoeuib.ttf")?,
        ])
    }
    #[cfg(target_os = "macos")]
    {
        let path = std::path::Path::new(MAC_FONTS).join("SFNS.ttf");
        let blob = crate::platform::map_file(&path)
            .ok_or_else(|| format!("{}: not readable", path.display()))?;
        let at = |weight: f32| {
            let coords =
                egui::epaint::text::VariationCoords::new([(b"wght", weight), (b"opsz", 17.0)]);
            egui::FontData::from_blob(blob.clone(), 0).tweak(egui::FontTweak {
                coords,
                ..Default::default()
            })
        };
        Ok([at(400.0), at(600.0), at(700.0)])
    }
    #[cfg(target_os = "linux")]
    {
        linux_fonts()
    }
    #[cfg(target_os = "ios")]
    {
        ios_fonts()
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
    {
        Err("the system font: not set up on this platform yet (docs/Native.md 3.3)".into())
    }
}

/// The system font as CoreText names it, the face found by its PostScript name; a variable SF at 400 / 600 / 700 of its
/// `wght` axis, unless the emphasized system font is another file (then that one is the semibold and bold).
#[cfg(target_os = "ios")]
fn ios_fonts() -> Result<[egui::FontData; 3], String> {
    use crate::platform::ios::{face_index, system_font_file};
    let (path, name) =
        system_font_file(false).ok_or("CoreText gave no file for the system font")?;
    let blob = crate::platform::map_file(&path)
        .ok_or_else(|| format!("{}: not readable", path.display()))?;
    let index = face_index(AsRef::<[u8]>::as_ref(&*blob), &name).unwrap_or(0);
    let bold = system_font_file(true);
    println!(
        "{}",
        serde_json::json!({"event": "fontsIos", "regular": [path.display().to_string(), name, index], "emphasized": bold.as_ref().map(|(p, n)| [p.display().to_string(), n.clone()])})
    );
    let at = |weight: f32| {
        let coords = egui::epaint::text::VariationCoords::new([(b"wght", weight), (b"opsz", 17.0)]);
        egui::FontData::from_blob(blob.clone(), index).tweak(egui::FontTweak {
            coords,
            ..Default::default()
        })
    };
    match bold {
        // The simulators' SF is one variable file (SFUI.ttf) with named instances: its axis then.
        Some((bp, bn)) if bp != path => {
            let bb = crate::platform::map_file(&bp)
                .ok_or_else(|| format!("{}: not readable", bp.display()))?;
            let bi = face_index(AsRef::<[u8]>::as_ref(&*bb), &bn).unwrap_or(0);
            let b = egui::FontData::from_blob(bb.clone(), bi);
            Ok([at(400.0), egui::FontData::from_blob(bb, bi), b])
        }
        _ => Ok([at(400.0), at(600.0), at(700.0)]),
    }
}

/// The desktop's sans-serif as fontconfig resolves it (one variable file for all three: its `wght` axis); without
/// fontconfig DejaVu Sans, Noto Sans or Liberation Sans from their usual folders. None: no UI.
#[cfg(target_os = "linux")]
fn linux_fonts() -> Result<[egui::FontData; 3], String> {
    use crate::platform::linux::{first_file, font_match};
    let data = |p: &std::path::Path, index: u32| {
        crate::platform::map_file(p)
            .map(|b| egui::FontData::from_blob(b, index & 0xffff))
            .ok_or_else(|| format!("{}: not readable", p.display()))
    };
    let at = |p: &std::path::Path, index: u32, weight: f32| -> Result<egui::FontData, String> {
        let coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
        Ok(data(p, index)?.tweak(egui::FontTweak {
            coords,
            ..Default::default()
        }))
    };
    let found: Vec<_> = [80, 180, 200]
        .iter()
        .map(|w| font_match(&format!("sans-serif:weight={w}")))
        .collect();
    if let [Some(r), Some(s), Some(b)] = &found[..] {
        println!(
            "{}",
            serde_json::json!({"event": "fontsLinux", "via": "fc-match", "regular": [r.0.display().to_string(), r.1, r.2], "semibold": [s.0.display().to_string(), s.1, s.2], "bold": [b.0.display().to_string(), b.1, b.2]})
        );
        if r.0 == b.0 && r.1 & 0xffff == b.1 & 0xffff {
            return Ok([
                at(&r.0, r.1, 400.0)?,
                at(&r.0, r.1, 600.0)?,
                at(&r.0, r.1, 700.0)?,
            ]);
        }
        return Ok([data(&r.0, r.1)?, data(&s.0, s.1)?, data(&b.0, b.1)?]);
    }
    for dir in [
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/dejavu",
        "/usr/share/fonts/TTF",
        "/usr/share/fonts/truetype",
    ] {
        let d = std::path::Path::new(dir);
        if let (Some(r), Some(b)) = (
            first_file(&[&d.join("DejaVuSans.ttf").to_string_lossy()]),
            first_file(&[&d.join("DejaVuSans-Bold.ttf").to_string_lossy()]),
        ) {
            println!(
                "{}",
                serde_json::json!({"event": "fontsLinux", "via": "files", "regular": r.display().to_string(), "bold": b.display().to_string()})
            );
            return Ok([data(&r, 0)?, data(&b, 0)?, data(&b, 0)?]);
        }
    }
    for (r, s, b) in [
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
        ),
    ] {
        if let (Some(r), Some(b)) = (first_file(&[r]), first_file(&[b])) {
            let s = first_file(&[s]).unwrap_or_else(|| b.clone());
            println!(
                "{}",
                serde_json::json!({"event": "fontsLinux", "via": "files", "regular": r.display().to_string(), "semibold": s.display().to_string(), "bold": b.display().to_string()})
            );
            return Ok([data(&r, 0)?, data(&s, 0)?, data(&b, 0)?]);
        }
    }
    Err("no system font: fontconfig's fc-match found no sans-serif font and none of DejaVu Sans / Noto Sans / Liberation Sans is installed".into())
}

#[cfg(target_os = "macos")]
const MAC_FONTS: &str = "/System/Library/Fonts";

/// The fallbacks for the glyphs the system font lacks (CJK titles, symbols), in order, each one that exists: read from
/// the system at run time, never shipped (their licences). STIX Two Math covers the Mathematical Alphanumeric Symbols
/// (U+1D400-1D7FF) of names like "𝑹𝑬𝑩𝑶𝑹𝑵" on Apple systems (Segoe UI Symbol on Windows). PingFang is not in
/// /System/Library/Fonts on macOS 27.
fn fallback_fonts() -> Vec<(&'static str, egui::FontData)> {
    #[cfg(windows)]
    {
        let dir = std::env::var_os("WINDIR")
            .map_or_else(
                || std::path::PathBuf::from(r"C:\Windows"),
                std::path::PathBuf::from,
            )
            .join("Fonts");
        let mut out = Vec::new();
        for (name, file, index) in [
            ("cjk-zh", "msyh.ttc", 1u32),
            ("cjk-ja", "YuGothM.ttc", 0),
            ("cjk-ko", "malgun.ttf", 0),
            ("symbols", "seguisym.ttf", 0),
        ] {
            if let Ok(bytes) = std::fs::read(dir.join(file)) {
                let mut fd = egui::FontData::from_owned(bytes);
                fd.index = index;
                out.push((name, fd));
            }
        }
        if !out.iter().any(|f| f.0.starts_with("cjk")) {
            eprintln!("the UI: no CJK font in {} (msyh.ttc, YuGothM.ttc, malgun.ttf): Chinese / Japanese / Korean text shows boxes", dir.display());
        }
        out
    }
    #[cfg(target_os = "macos")]
    {
        let dir = std::path::Path::new(MAC_FONTS);
        let mut out = Vec::new();
        for (name, file, index) in [
            ("cjk-zh", "Hiragino Sans GB.ttc", 0u32),
            ("cjk-ja", "ヒラギノ角ゴシック W3.ttc", 0),
            ("cjk-ko", "AppleSDGothicNeo.ttc", 0),
            ("symbols", "Apple Symbols.ttf", 0),
            ("math", "Supplemental/STIXTwoMath.otf", 0),
        ] {
            if let Some(blob) = crate::platform::map_file(&dir.join(file)) {
                out.push((name, egui::FontData::from_blob(blob, index)));
            }
        }
        if !out.iter().any(|f| f.0.starts_with("cjk")) {
            eprintln!("the UI: no CJK font in {MAC_FONTS} (Hiragino Sans GB.ttc, ヒラギノ角ゴシック W3.ttc, AppleSDGothicNeo.ttc): Chinese / Japanese / Korean text shows boxes");
        }
        out
    }
    // fontconfig's choice per language, kept only when it really covers the language and is not the UI's own font;
    // then DejaVu Sans for symbols.
    #[cfg(target_os = "linux")]
    {
        use crate::platform::linux::font_match;
        let regular = font_match("sans-serif:weight=80").map(|r| (r.0, r.1));
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for (name, lang) in [("cjk-zh", "zh-cn"), ("cjk-ja", "ja"), ("cjk-ko", "ko")] {
            let Some((file, index, family, langs)) = font_match(&format!("sans-serif:lang={lang}"))
            else {
                continue;
            };
            let covers = langs.split('|').any(|l| l == lang);
            if !covers
                || regular
                    .as_ref()
                    .is_some_and(|r| r.0 == file && r.1 == index)
            {
                continue;
            }
            if let Some(blob) = crate::platform::map_file(&file) {
                seen.push(format!("{name}: {family} ({}, {index})", file.display()));
                out.push((name, egui::FontData::from_blob(blob, index & 0xffff)));
            }
        }
        if let Some((file, index, family, _)) = font_match("DejaVu Sans")
            .filter(|f| f.2 == "DejaVu Sans" && regular.as_ref().is_none_or(|r| r.0 != f.0))
        {
            if let Some(blob) = crate::platform::map_file(&file) {
                seen.push(format!("symbols: {family} ({})", file.display()));
                out.push(("symbols", egui::FontData::from_blob(blob, index & 0xffff)));
            }
        }
        println!(
            "{}",
            serde_json::json!({"event": "fontsLinuxFallbacks", "fonts": seen})
        );
        if !out.iter().any(|f| f.0.starts_with("cjk")) {
            eprintln!("the UI: fontconfig has no Chinese / Japanese / Korean font (e.g. Noto Sans CJK: fonts-noto-cjk, google-noto-sans-cjk-fonts, noto-fonts-cjk): such text shows boxes");
        }
        out
    }
    // By PostScript name through CoreText (iOS keeps them in collections). A face without outlines egui can draw (iOS
    // 26's PingFang) is left out: its characters would draw as nothing instead of falling through. iOS 26 has no such
    // Chinese font: hanzi outside Hiragino's and Apple SD Gothic Neo's sets show boxes.
    #[cfg(target_os = "ios")]
    {
        use crate::platform::ios::{face_index, has_outlines, named_font_file};
        let mut out = Vec::new();
        let mut seen = Vec::new();
        let mut skipped = Vec::new();
        for (name, ps) in [
            ("cjk-zh", "PingFangSC-Regular"),
            ("cjk-ja", "HiraginoSans-W3"),
            ("cjk-ko", "AppleSDGothicNeo-Regular"),
            ("math", "STIXTwoMath-Regular"),
        ] {
            let Some(path) = named_font_file(ps) else {
                continue;
            };
            if let Some(blob) = crate::platform::map_file(&path) {
                let bytes = AsRef::<[u8]>::as_ref(&*blob);
                let index = face_index(bytes, ps).unwrap_or(0);
                if !has_outlines(bytes, index) {
                    skipped.push(format!(
                        "{name}: {ps} ({}, {index}): no glyf / CFF outlines",
                        path.display()
                    ));
                    continue;
                }
                seen.push(format!("{name}: {ps} ({}, {index})", path.display()));
                out.push((name, egui::FontData::from_blob(blob, index)));
            }
        }
        println!(
            "{}",
            serde_json::json!({"event": "fontsIosFallbacks", "fonts": seen, "skipped": skipped})
        );
        out
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
    {
        Vec::new()
    }
}

/// The fallback fonts' names, for the report.
pub static FALLBACKS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// The system's three weights, each followed by the fallbacks; the fallbacks' names.
fn definitions() -> Result<(egui::FontDefinitions, Vec<String>), String> {
    let [regular, semibold, bold] = system_fonts()?;
    let mut fonts = egui::FontDefinitions::empty();
    for (name, fd) in [("regular", regular), ("semibold", semibold), ("bold", bold)] {
        fonts.font_data.insert(name.into(), std::sync::Arc::new(fd));
    }
    let mut chain: Vec<String> = Vec::new();
    for (name, fd) in fallback_fonts() {
        fonts.font_data.insert(name.into(), std::sync::Arc::new(fd));
        chain.push(name.into());
    }
    let with = |first: &[&str]| -> Vec<String> {
        first
            .iter()
            .map(|s| (*s).to_owned())
            .chain(chain.iter().cloned())
            .collect()
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with(&["regular"]));
    fonts
        .families
        .insert(FontFamily::Monospace, with(&["regular"]));
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        with(&["semibold", "regular"]),
    );
    fonts
        .families
        .insert(FontFamily::Name("bold".into()), with(&["bold", "regular"]));
    Ok((fonts, chain))
}

pub fn install(ctx: &egui::Context) -> Result<(), String> {
    let (fonts, chain) = definitions()?;
    let _ = FALLBACKS.set(chain);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|style| {
        style
            .text_styles
            .insert(egui::TextStyle::Body, font(13.0, Weight::Regular));
        style
            .text_styles
            .insert(egui::TextStyle::Button, font(13.0, Weight::Regular));
        style
            .text_styles
            .insert(egui::TextStyle::Small, font(11.0, Weight::Regular));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, font(15.0, Weight::Bold));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, font(13.0, Weight::Regular));
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(TEXT);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = PANEL;
        v.extreme_bg_color = rgba(0, 0, 0, 0.35);
        v.selection.bg_fill = rgba(232, 49, 125, 0.45);
        v.selection.stroke = egui::Stroke::new(1.0, TEXT);
        v.text_cursor.stroke = egui::Stroke::new(1.5, TEXT);
        v.widgets.inactive.bg_fill = rgba(255, 255, 255, 0.06);
        v.widgets.hovered.bg_fill = HOVER;
        v.widgets.active.bg_fill = rgba(255, 255, 255, 0.14);
        style.spacing.item_spacing = egui::vec2(8.0, 4.0);
    });
    Ok(())
}

/// The macOS chain on this Mac's fonts (`cargo test -p bsr-app --release -- --ignored --nocapture mac_fallback_chain`):
/// the fullwidth forms and the Mathematical Alphanumeric Symbols drawn by a face, and what the "math" face costs (egui
/// builds a face when text first needs it).
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use egui::epaint::text::{Fonts, TextOptions};

    #[test]
    #[ignore]
    fn mac_fallback_chain() {
        let id = font(13.0, Weight::Bold);
        let line = "EVIL SIMON: \u{1D479}\u{1D46C}\u{1D469}\u{1D476}\u{1D479}\u{1D475} \u{FF30}\u{FF21}\u{FF30}\u{FF25}\u{FF32}\u{FF23}\u{FF35}\u{FF34}\u{FF33}";
        for round in 0..6 {
            let with_math = round % 2 == 1;
            let t = std::time::Instant::now();
            let (mut defs, _) = definitions().expect("the system's fonts");
            if !with_math {
                defs.font_data.remove("math");
                for chain in defs.families.values_mut() {
                    chain.retain(|n| n != "math");
                }
            }
            let load = t.elapsed().as_secs_f64() * 1e3;
            let mut fonts = Fonts::new(TextOptions::default(), defs);
            let mut view = fonts.with_pixels_per_point(2.0);
            let t = std::time::Instant::now();
            view.layout_no_wrap("BeatLeader Replays".into(), id.clone(), Color32::WHITE);
            let plain = t.elapsed().as_secs_f64() * 1e3;
            let t = std::time::Instant::now();
            let galley = view.layout_no_wrap(line.into(), id.clone(), Color32::WHITE);
            let through = t.elapsed().as_secs_f64() * 1e3;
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
