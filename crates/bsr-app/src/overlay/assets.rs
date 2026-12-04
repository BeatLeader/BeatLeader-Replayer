pub(crate) const HUD_FONT_JSON: &str = include_str!("../../../../web/assets/fonts/Teko-Bold.json");
pub(crate) const HUD_FONT_PNG: &[u8] = include_bytes!("../../../../web/assets/fonts/Teko-Bold.png");
pub(crate) const TMP_FONT_JSON: &str =
    include_str!("../../../../web/assets/hitscores/teko-medium-sdf.json");
pub(crate) const TMP_FONT_PNG: &[u8] =
    include_bytes!("../../../../web/assets/hitscores/teko-medium-sdf.png");
/// The missed note, the bad cut and the centre cut line, in HitScores' sprite order.
pub(crate) const SPRITES: [&[u8]; 3] = [
    include_bytes!("../../../../web/assets/hitscores/missed-note.png"),
    include_bytes!("../../../../web/assets/hitscores/bad-cut-note.png"),
    include_bytes!("../../../../web/assets/hitscores/perfect-center-cut-line.png"),
];
