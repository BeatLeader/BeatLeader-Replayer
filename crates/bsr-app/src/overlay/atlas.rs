use bsr_shell_hud::atlas::Atlas;
use bsr_shell_hud::hit_scores::HitScores;
use bsr_shell_hud::tmp_text::TmpFont;

use super::assets::{HUD_FONT_PNG, SPRITES, TMP_FONT_JSON, TMP_FONT_PNG};
use super::glyphs::SystemGlyphs;

/// The hit score font's row in the atlas, under the HUD font.
const TMP_FONT_Y: usize = 512;

struct Image {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// RGBA as the page's canvas gives it back: premultiplied storage turns transparent pixels black.
fn canvas_image(png: &[u8]) -> Result<Image, String> {
    let image = image::load_from_memory(png)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut rgba = image.into_raw();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            pixel[..3].fill(0);
        }
    }
    Ok(Image {
        width,
        height,
        rgba,
    })
}

/// The HUD font, the hit score font, its arrows and sprites in one atlas; the hit scores placed in it.
pub(super) fn build() -> Result<(Atlas, HitScores), String> {
    let mut atlas = Atlas::default();
    let hud_font = canvas_image(HUD_FONT_PNG)?;
    atlas.put(0, 0, hud_font.width, hud_font.height, &hud_font.rgba);
    // The game's SDF stored as 1 - alpha in rgb: the glyph shader reads 0.5 - median(rgb).
    let sdf = canvas_image(TMP_FONT_PNG)?;
    let inverted: Vec<u8> = sdf
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [255 - p[3], 255 - p[3], 255 - p[3], 255])
        .collect();
    atlas.put(0, TMP_FONT_Y, sdf.width, sdf.height, &inverted);
    let sprites: Vec<Image> = SPRITES
        .iter()
        .map(|png| canvas_image(png))
        .collect::<Result<_, _>>()?;
    let font = TmpFont::from_json(TMP_FONT_JSON)?;
    let (mut hits, arrows) = HitScores::new(
        font,
        [
            (sprites[0].width, sprites[0].height),
            (sprites[1].width, sprites[1].height),
            (sprites[2].width, sprites[2].height),
        ],
    );
    atlas.put(
        arrows.x,
        arrows.y,
        arrows.width,
        arrows.height,
        &arrows.rgba,
    );
    hits.set_glyph_source(SystemGlyphs::shared());
    for patch in hits.take_patches() {
        atlas.put(patch.x, patch.y, patch.width, patch.height, &patch.rgba);
    }
    for (k, sprite) in sprites.iter().enumerate() {
        let place = hits.sprites[k];
        atlas.put(
            place.x as usize,
            place.y as usize,
            sprite.width,
            sprite.height,
            &sprite.rgba,
        );
    }
    Ok((atlas, hits))
}
