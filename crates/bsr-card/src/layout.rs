//! The cards' shared design: beatleader-server docs/replay-preview-v2.html (and preview-v2-kit.css, its copy for the
//! other cards) with its "smoke" glass and mixed type, in the CSS px of the 512 x 268 box. Drawn at `width / 512`
//! device px per CSS px. Each card's own module has the rest of its page's values.

use crate::score::Rgb;

pub const WIDTH: f32 = 512.0;
pub const HEIGHT: f32 = 268.0;
pub const RADIUS: f32 = 16.0;
pub const BACKGROUND: [u8; 3] = [13, 10, 20];

/// Both covers (`object-fit: cover`), oversized so that their blur never fades at the card's edges.
pub const COVER_BOX: Area = Area {
    left: -64.0,
    top: -64.0,
    width: 640.0,
    height: 396.0,
};

/// CSS `filter: blur() saturate() brightness()`.
pub struct Filter {
    pub blur: f32,
    pub saturate: f32,
    pub brightness: f32,
}

pub const PANEL_FILTER: Filter = Filter {
    blur: 3.0,
    saturate: 1.05,
    brightness: 0.57,
};
pub const FRAME_FILTER: Filter = Filter {
    blur: 10.0,
    saturate: 2.05,
    brightness: 0.5,
};

pub const FRAME: f32 = 6.0;
pub const PANEL_RADIUS: f32 = 10.0;
pub const NOTCH_RADIUS: f32 = 7.0;
pub const NOTCH_FILLET: f32 = 9.0;

/// The saber colours' radial glows in the panel: the left one at the bottom left, the right one at the top right.
pub const GLOW: f32 = 0.2;
pub const GLOW_RIGHT: f32 = 0.9;
pub const GLOW_RADII: (f32, f32) = (0.75, 0.95);
pub const GLOW_END: f32 = 0.7;

/// The panel's vertical shade: `alpha` at each stop's fraction of the height.
pub const SHADE_COLOR: [u8; 3] = [8, 4, 16];
pub const SHADE_STOPS: [(f32, f32); 4] = [(0.0, 0.2), (0.32, 0.0), (0.62, 0.0), (1.0, 0.38)];

/// The carve's floor: the frame's ring grown by `FLOOR_DEPTH` and blurred, minus the ring blurred by `WALL_WIDTH`.
pub const WALL_WIDTH: f32 = 0.5;
pub const FLOOR_DEPTH: f32 = 5.0;
pub const FLOOR_BLUR: f32 = 3.0;
pub const FLOOR_SHADE: f32 = 0.14;

pub const TINT: [u8; 3] = [14, 10, 22];
pub const FROST: f32 = 0.29;
/// The saber colours in the frame: a linear gradient, clear between its 40 % and 60 %.
pub const SABER: f32 = 0.51;
pub const SABER_CLEAR: (f32, f32) = (0.4, 0.6);
/// The difficulty's colour in the frame: an ellipse from the card's top-right corner, its radii these shares of the
/// card's width and height.
pub const DIFF_GLOW: f32 = 0.51;
pub const DIFF_GLOW_RADII: f32 = 0.45;
pub const GRAIN: f32 = 0.3;

/// The body's colours: the sabers' (the panel's glows, the logo and the frame's gradient at its CSS angle) and the
/// difficulty glow in the frame.
pub struct Colors {
    pub sabers: (Rgb, Rgb),
    pub saber_angle_deg: f32,
    pub diff: Option<Rgb>,
}

impl Colors {
    /// preview-v2-kit.css.
    pub fn kit(sabers: (Rgb, Rgb)) -> Colors {
        Colors {
            sabers,
            saber_angle_deg: 32.0,
            diff: None,
        }
    }
}
pub const GRAIN_FREQUENCY: f32 = 0.85;
pub const GRAIN_OCTAVES: u32 = 2;

/// The BeatLeader Replays logo coloured by the saber gradient, turned and zoomed so that its chevrons cross the card.
pub const LOGO_PANEL: f32 = 0.27;
pub const LOGO_FRAME: f32 = 0.06;
pub const LOGO_POSITION: (f32, f32) = (256.2 + 1.0, 132.4 - 9.0);
pub const LOGO_ANGLE_DEG: f32 = 20.0;
pub const LOGO_SCALE: f32 = 1.21 * 3.554;
pub const LOGO_CENTER: (f32, f32) = (135.275, 126.95);
pub const LOGO_GRADIENT: [(f32, f32); 2] = [(204.8, 160.8), (307.2, 107.2)];

pub const TAB_PAD: f32 = 4.5;
pub const TAB_TEXT: f32 = 17.0;
pub const TAB_ICON: f32 = 18.0;
pub const TAB_STAR: f32 = 0.78;
pub const TAB_STAR_MARGIN_EM: f32 = -0.1;
pub const TAB_GAP: f32 = 5.0;
pub const TAB_BELOW_FRAME: f32 = 17.0;
/// The icon, label and star: rgb(255 255 255 / this).
pub const TAB_ALPHA: f32 = 0.72;

pub const AVATAR: Area = Area {
    left: 76.0,
    top: 67.0,
    width: 134.0,
    height: 134.0,
};
pub const AVATAR_SHADOW: Shadow = Shadow {
    y: 8.0,
    blur: 22.0,
    alpha: 0.5,
};
pub const EFFECT: Area = Area {
    left: 42.0,
    top: 33.0,
    width: 202.0,
    height: 202.0,
};

/// Top to bottom, as CSS lists them.
pub const TEXT_SHADOWS: [Shadow; 2] = [
    Shadow {
        y: 1.0,
        blur: 2.0,
        alpha: 0.45,
    },
    Shadow {
        y: 4.0,
        blur: 16.0,
        alpha: 0.35,
    },
];

pub const NAME: Area = Area {
    left: 18.0,
    top: 18.0,
    width: 250.0,
    height: 42.0,
};
pub const NAME_LINE: f32 = 1.12;
pub const NAME_SIZES: (f32, f32) = (26.0, 14.0);

pub const ACCURACY: Area = Area {
    left: 251.0,
    top: 62.0,
    width: 236.0,
    height: 54.0,
};
pub const ACCURACY_SIZES: (f32, f32) = (58.0, 40.0);
pub const RANK: Area = Area {
    left: 251.0,
    top: 114.0,
    width: 236.0,
    height: 38.0,
};
pub const RANK_SIZES: (f32, f32) = (36.0, 24.0);
pub const SEP_MARGIN_EM: f32 = 0.28;
pub const SEP_OPACITY: f32 = 0.5;
pub const UNIT_SCALE: f32 = 0.64;
pub const UNIT_MARGIN_EM: f32 = 0.06;
pub const UNIT_OPACITY: f32 = 0.85;
/// Teko's capitals sit high in a line box.
pub const NUMBER_NUDGE_EM: f32 = 0.077;

pub const CHIPS_LEFT: f32 = 251.0;
pub const CHIPS_TOP: f32 = 158.0;
pub const CHIPS_WIDTH: f32 = 236.0;
pub const CHIPS_GAP: f32 = 5.0;
pub const CHIP_HEIGHT: f32 = 20.0;
pub const CHIP_PAD: f32 = 8.0;
pub const CHIP_RADIUS: f32 = 6.0;
pub const CHIP_GAP: f32 = 5.0;
pub const CHIP_TEXT: f32 = 11.0;
pub const CHIP_TRACKING_EM: f32 = 0.06;
pub const CHIP_ICON: f32 = 10.0;
pub const CHIP_FILL: f32 = 0.2;
pub const CONTEXT_FILL: f32 = 0.28;
/// The replay card's full combo chip.
pub const FC_FILL: (Rgb, f32) = (Rgb(243, 197, 77), 0.85);
pub const FC_TEXT: Rgb = Rgb(74, 46, 4);
pub const CHIP_BACKDROP_BLUR: f32 = 8.0;
pub const CHIP_BACKDROP_SATURATE: f32 = 1.4;
pub const CHIP_SHADOW: Shadow = Shadow {
    y: 2.0,
    blur: 6.0,
    alpha: 0.2,
};
/// Difficulty chips: the colour at 78 %; one present but not shown at 26 % over rgb(0 0 0 / 0.2), its text at 0.7.
pub const DIFF_FILL: f32 = 0.78;
pub const DIFF_OFF_MIX: f32 = 0.26;
pub const DIFF_OFF_BACK: f32 = 0.2;
pub const DIFF_OFF_TEXT: f32 = 0.7;
pub const DIFF_STAR: f32 = 9.0;
pub const DIFF_STAR_MARGIN: f32 = -2.0;
/// The website draws its Maps icon at 1.4em: larger than the other chip icons, into negative margins.
pub const MAP_ICON_SCALE: f32 = 17.0 / 12.0;
pub const MAP_ICON_MARGIN: f32 = -2.0;

/// The body's `font: 14px/1.4`: the line height of elements without their own.
pub const LINE: f32 = 1.4;

/// `.kicker`: a small caps label above a block.
pub const KICKER_TEXT: f32 = 11.0;
pub const KICKER_TRACKING_EM: f32 = 0.16;
pub const KICKER_ALPHA: f32 = 0.72;
pub const KICKER_ICON: f32 = 11.0;
pub const KICKER_GAP: f32 = 6.0;
pub const SMALL_SHADOWS: [Shadow; 1] = [Shadow {
    y: 1.0,
    blur: 2.0,
    alpha: 0.45,
}];

pub const SONG: Area = Area {
    left: 21.0,
    top: 203.0,
    width: 470.0,
    height: 50.0,
};
pub const SONG_LINE: f32 = 1.1;
pub const SONG_SIZES: (f32, f32) = (30.0, 19.0);
pub const SONG_FIT_WIDTH: f32 = 466.0;
pub const SONG_TWO_LINES: f32 = 17.0;

#[derive(Clone, Copy)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    pub fn center_x(&self) -> f32 {
        self.left + self.width / 2.0
    }
}

/// CSS `box-shadow` / `text-shadow`: a black copy moved down by `y` and blurred by `blur` (twice the deviation).
pub struct Shadow {
    pub y: f32,
    pub blur: f32,
    pub alpha: f32,
}

/// The card at `width` device px: its height and the device px per CSS px.
#[derive(Clone, Copy)]
pub struct View {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl View {
    pub fn new(width: u32) -> View {
        View {
            width,
            height: (width as f32 * HEIGHT / WIDTH).round() as u32,
            scale: width as f32 / WIDTH,
        }
    }

    pub fn px(&self, css: f32) -> f32 {
        css * self.scale
    }

    /// The card's height in CSS px (268 up to the rounding of the device height).
    pub fn css_height(&self) -> f32 {
        self.height as f32 / self.scale
    }
}
