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

/// The fallback fonts' names, for the report.
pub static FALLBACKS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// The system's three weights, each followed by the fallbacks; the fallbacks' names.
pub(crate) fn definitions() -> Result<(egui::FontDefinitions, Vec<String>), String> {
    let [regular, semibold, bold] = crate::platform::system_fonts()?;
    let mut fonts = egui::FontDefinitions::empty();
    for (name, fd) in [("regular", regular), ("semibold", semibold), ("bold", bold)] {
        fonts.font_data.insert(name.into(), std::sync::Arc::new(fd));
    }
    let mut chain: Vec<String> = Vec::new();
    for (name, fd) in crate::platform::fallback_fonts() {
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
