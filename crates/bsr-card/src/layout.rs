//! The card's proportions: BeatLeader's embed layout (EmbedLayout.cs) with the restyled card's frame, tab, pills and
//! type sizes. `_W` values are fractions of the width, `_H` of the height; text is placed by the centre of its capitals.

/// BeatLeader's embed: 512 x 268.
pub const ASPECT: f32 = 512.0 / 268.0;

pub const OUTER_RADIUS_W: f32 = 0.026;
pub const FRAME_W: f32 = 0.0104;
pub const PANEL_RADIUS_W: f32 = 0.0156;
pub const PANEL_FILLET_H: f32 = 0.012;

pub const TAB_HEIGHT_H: f32 = 0.092;
pub const TAB_CORNER_H: f32 = 0.025;
pub const TAB_TEXT_H: f32 = 0.06;
pub const TAB_PAD_LEFT_H: f32 = 0.024;
pub const TAB_ICON_H: f32 = 0.066;
pub const TAB_GAP_H: f32 = 0.024;
pub const TAB_STAR_H: f32 = 0.047;
pub const TAB_PAD_RIGHT_H: f32 = 0.03;

pub const AVATAR_X_W: f32 = 0.28;
pub const AVATAR_Y_H: f32 = 0.5;
pub const AVATAR_DIAMETER_H: f32 = 0.5;
pub const EFFECT_SCALE: f32 = 1.5;

pub const NAME_Y_H: f32 = 0.147;
pub const NAME_MAX_TEXT_H: f32 = 0.097;
pub const NAME_MIN_TEXT_H: f32 = 0.05;
pub const NAME_WIDTH_W: f32 = 0.47;

pub const STATS_X_W: f32 = 0.72;
pub const ACCURACY_Y_H: f32 = 0.329;
pub const ACCURACY_CAP_H: f32 = 0.136;
pub const RANK_Y_H: f32 = 0.494;
pub const RANK_CAP_H: f32 = 0.084;
pub const PP_SCALE: f32 = 0.58;
pub const PP_GAP_H: f32 = 0.006;
pub const DOT_DIAMETER_H: f32 = 0.035;
pub const DOT_GAP_H: f32 = 0.045;

pub const PILLS_Y_H: f32 = 0.6256;
pub const PILL_HEIGHT_H: f32 = 0.073;
pub const PILL_RADIUS_H: f32 = 0.017;
pub const PILL_CAP_H: f32 = 0.0297;
pub const PILL_PAD_H: f32 = 0.027;
pub const PILL_GAP_H: f32 = 0.02;
pub const BARS_WIDTH_H: f32 = 0.03;
pub const BARS_GAP_H: f32 = 0.017;

pub const SONG_Y_H: f32 = 0.85;
pub const SONG_MAX_TEXT_H: f32 = 0.111;
pub const SONG_MIN_TEXT_H: f32 = 0.085;
pub const SONG_WIDTH_W: f32 = 0.92;
pub const SONG_TWO_LINE_TEXT_H: f32 = 0.064;
pub const SONG_LINE_GAP_H: f32 = 0.0705;
pub const SONG_TWO_LINE_WIDTH_W: f32 = 0.9;

pub const SHADOW_OFFSET_H: f32 = 0.005;
pub const SHADOW_BLUR_H: f32 = 0.008;
pub const SHADOW_OPACITY: f32 = 0.55;

/// The cover, darkened as BeatLeader's (CoverTintColor) and softened.
pub const COVER_TINT: f32 = 0.6;
pub const COVER_BLUR_W: f32 = 0.003;
pub const PANEL_SHADE: f32 = 0.3;
pub const PANEL_SHADE_WIDTH_W: f32 = 0.022;

pub const FRAME_BASE: [f32; 3] = [34.0, 30.0, 42.0];
pub const FRAME_COLOR_MIN: f32 = 0.25;
pub const FRAME_COLOR_MAX: f32 = 0.68;

/// The tab's and pills' labels are heavier than Noto Sans Bold: outlines stroked and glyphs spread, in ems.
pub const LABEL_BOLDEN_EM: f32 = 0.04;
pub const LABEL_TRACKING_EM: f32 = 0.06;

pub const TAB_TEXT_WHITENESS: f32 = 0.6;
pub const BADGE_FILL_ALPHA: f32 = 0.3;
pub const CONTEXT_FILL_ALPHA: f32 = 0.38;
pub const PP_ALPHA: f32 = 0.85;
pub const DOT_ALPHA: f32 = 0.6;

#[derive(Clone, Copy)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub fn from_width(width: u32) -> (u32, u32) {
        (width, (width as f32 / ASPECT).round() as u32)
    }

    pub fn w(&self, fraction: f32) -> f32 {
        self.width * fraction
    }

    pub fn h(&self, fraction: f32) -> f32 {
        self.height * fraction
    }
}
