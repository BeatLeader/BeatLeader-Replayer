use egui::{pos2, vec2, Color32, Pos2, Rect};

use super::{Icon, Icons};

macro_rules! mask_table {
    () => {
        include!(concat!(env!("OUT_DIR"), "/characteristics.rs"))
    };
}
const MASKS: &[(&str, u32, &[u8])] = &mask_table!();

impl Icons {
    /// A characteristic's icon `side` points wide centred on `center`; the cube, `cube_side` wide, for one without.
    pub fn paint_characteristic(
        &mut self,
        ui: &egui::Ui,
        characteristic: Option<&str>,
        center: Pos2,
        side: f32,
        cube_side: f32,
        color: Color32,
    ) {
        let mask = characteristic
            .and_then(bsr_shell_play::preview::characteristic_icon)
            .and_then(|file| MASKS.iter().find(|(name, ..)| *name == file));
        let Some(&(file, mask_px, alpha)) = mask else {
            let cube = Rect::from_center_size(center, vec2(cube_side, cube_side));
            return self.paint(ui, Icon::Cube, cube, color);
        };
        let ppp = ui.ctx().pixels_per_point();
        let px = (side * ppp).round().max(1.0) as u32;
        let texture = self
            .characteristics
            .entry((file, px))
            .or_insert_with(|| mask_texture(ui.ctx(), file, mask_px, alpha, px));
        let size = px as f32 / ppp;
        let min = center - vec2(size, size) / 2.0;
        let min = pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
        ui.painter().image(
            texture.id(),
            Rect::from_min_size(min, vec2(size, size)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            color,
        );
    }
}

fn mask_texture(
    ctx: &egui::Context,
    file: &str,
    mask_px: u32,
    alpha: &[u8],
    px: u32,
) -> egui::TextureHandle {
    let scaled = image::GrayImage::from_raw(mask_px, mask_px, alpha.to_vec())
        .map(|full| {
            image::imageops::resize(&full, px, px, image::imageops::FilterType::Triangle).into_raw()
        })
        .unwrap_or_else(|| vec![0; (px * px) as usize]);
    let rgba: Vec<u8> = scaled.iter().flat_map(|a| [255, 255, 255, *a]).collect();
    ctx.load_texture(
        format!("characteristic {file} {px}"),
        egui::ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &rgba),
        egui::TextureOptions::LINEAR,
    )
}

#[cfg(test)]
mod tests {
    use super::MASKS;

    #[test]
    fn every_page_icon_is_embedded() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web/assets/characteristics");
        let files = std::fs::read_dir(dir).unwrap().count();
        assert_eq!(MASKS.len(), files);
        for (name, px, alpha) in MASKS {
            assert_eq!(alpha.len(), (px * px) as usize, "{name}");
            assert!(alpha.contains(&255), "{name}: no solid pixel");
        }
    }
}
