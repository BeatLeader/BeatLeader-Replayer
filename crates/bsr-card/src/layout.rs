//! The cards' shared design in the CSS px of the 512 x 268 box, drawn at `width / 512` device px per CSS px.

use crate::colors::Rgb;

pub(crate) const WIDTH: f32 = 512.0;
pub(crate) const HEIGHT: f32 = 268.0;
pub(crate) const RADIUS: f32 = 16.0;
pub(crate) const BACKGROUND: Rgb = Rgb(13, 10, 20);

/// Both covers, cropped to fill, oversized so that their blur never fades at the card's edges.
pub(crate) const COVER_BOX: Area = Area {
    left: -64.0,
    top: -64.0,
    width: 640.0,
    height: 396.0,
};

pub(crate) struct Filter {
    pub(crate) blur: f32,
    pub(crate) saturate: f32,
    pub(crate) brightness: f32,
}

pub(crate) const PANEL_FILTER: Filter = Filter {
    blur: 3.0,
    saturate: 1.05,
    brightness: 0.57,
};
pub(crate) const FRAME_FILTER: Filter = Filter {
    blur: 10.0,
    saturate: 2.05,
    brightness: 0.5,
};

pub(crate) const FRAME: f32 = 6.0;
pub(crate) const PANEL_RADIUS: f32 = 10.0;
pub(crate) const NOTCH_RADIUS: f32 = 7.0;
pub(crate) const NOTCH_FILLET: f32 = 9.0;

/// The saber colours' radial glows in the panel: the left one at the bottom left, the right one at the top right.
pub(crate) const GLOW: f32 = 0.2;
pub(crate) const GLOW_RIGHT: f32 = 0.9;
pub(crate) const GLOW_RADII: (f32, f32) = (0.75, 0.95);
pub(crate) const GLOW_END: f32 = 0.7;

/// The panel's vertical shade: `alpha` at each stop's fraction of the height.
pub(crate) const SHADE_COLOR: Rgb = Rgb(8, 4, 16);
pub(crate) const SHADE_STOPS: [(f32, f32); 4] = [(0.0, 0.2), (0.32, 0.0), (0.62, 0.0), (1.0, 0.38)];

/// The carve's floor: the frame's ring grown by `FLOOR_DEPTH` and blurred, minus the ring blurred by `WALL_WIDTH`.
pub(crate) const WALL_WIDTH: f32 = 0.5;
pub(crate) const FLOOR_DEPTH: f32 = 5.0;
pub(crate) const FLOOR_BLUR: f32 = 3.0;
pub(crate) const FLOOR_SHADE: f32 = 0.14;

pub(crate) const TINT: Rgb = Rgb(14, 10, 22);
pub(crate) const FROST: f32 = 0.29;
/// The saber colours in the frame: a linear gradient, clear between its 40 % and 60 %.
pub(crate) const SABER: f32 = 0.51;
pub(crate) const SABER_CLEAR: (f32, f32) = (0.4, 0.6);
/// The difficulty's colour in the frame: an ellipse from the card's top-right corner, its radii these shares of the
/// card's width and height.
pub(crate) const DIFFICULTY_GLOW: f32 = 0.51;
pub(crate) const DIFFICULTY_GLOW_RADII: f32 = 0.45;
pub(crate) const GRAIN: f32 = 0.3;
pub(crate) const GRAIN_FREQUENCY: f32 = 0.85;
pub(crate) const GRAIN_OCTAVES: u32 = 2;

/// The body's colours: the sabers' (the panel's glows, the logo and the frame's gradient at its angle) and the
/// difficulty glow in the frame.
pub(crate) struct Colors {
    pub(crate) sabers: (Rgb, Rgb),
    pub(crate) saber_angle_deg: f32,
    pub(crate) difficulty: Option<Rgb>,
}

impl Colors {
    /// The cards other than the replay's: their own gradient angle, no difficulty glow.
    pub(crate) fn sabers(sabers: (Rgb, Rgb)) -> Colors {
        Colors {
            sabers,
            saber_angle_deg: 32.0,
            difficulty: None,
        }
    }
}

/// The BeatLeader Replays logo coloured by the saber gradient, turned and zoomed so that its chevrons cross the card.
pub(crate) const LOGO_PANEL: f32 = 0.27;
pub(crate) const LOGO_FRAME: f32 = 0.06;
pub(crate) const LOGO_POSITION: (f32, f32) = (256.2 + 1.0, 132.4 - 9.0);
pub(crate) const LOGO_ANGLE_DEG: f32 = 20.0;
pub(crate) const LOGO_SCALE: f32 = 1.21 * 3.554;
pub(crate) const LOGO_CENTER: (f32, f32) = (135.275, 126.95);
pub(crate) const LOGO_GRADIENT: [(f32, f32); 2] = [(204.8, 160.8), (307.2, 107.2)];

pub(crate) const TAB_PAD: f32 = 4.5;
pub(crate) const TAB_TEXT_SIZE: f32 = 17.0;
pub(crate) const TAB_ICON: f32 = 18.0;
pub(crate) const TAB_STAR: f32 = 0.78;
pub(crate) const TAB_STAR_MARGIN_EM: f32 = -0.1;
pub(crate) const TAB_GAP: f32 = 5.0;
pub(crate) const TAB_BELOW_FRAME: f32 = 17.0;
/// The icon, label and star: white at this alpha.
pub(crate) const TAB_ALPHA: f32 = 0.72;

pub(crate) const AVATAR: Area = Area {
    left: 76.0,
    top: 67.0,
    width: 134.0,
    height: 134.0,
};
pub(crate) const AVATAR_SHADOW: Shadow = Shadow {
    y: 8.0,
    blur: 22.0,
    alpha: 0.5,
};
pub(crate) const EFFECT: Area = Area {
    left: 42.0,
    top: 33.0,
    width: 202.0,
    height: 202.0,
};

/// Top to bottom.
pub(crate) const TEXT_SHADOWS: [Shadow; 2] = [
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

pub(crate) const NAME: Area = Area {
    left: 18.0,
    top: 18.0,
    width: 250.0,
    height: 42.0,
};
pub(crate) const NAME_LINE_HEIGHT: f32 = 1.12;
pub(crate) const NAME_SIZES: (f32, f32) = (26.0, 14.0);

pub(crate) const ACCURACY: Area = Area {
    left: 251.0,
    top: 62.0,
    width: 236.0,
    height: 54.0,
};
pub(crate) const ACCURACY_SIZES: (f32, f32) = (58.0, 40.0);
pub(crate) const RANK: Area = Area {
    left: 251.0,
    top: 114.0,
    width: 236.0,
    height: 38.0,
};
pub(crate) const RANK_SIZES: (f32, f32) = (36.0, 24.0);
pub(crate) const SEPARATOR_MARGIN_EM: f32 = 0.28;
pub(crate) const SEPARATOR_OPACITY: f32 = 0.5;
pub(crate) const UNIT_SCALE: f32 = 0.64;
pub(crate) const UNIT_MARGIN_EM: f32 = 0.06;
pub(crate) const UNIT_OPACITY: f32 = 0.85;
/// Teko's capitals sit high in a line box.
pub(crate) const NUMBER_NUDGE_EM: f32 = 0.077;

pub(crate) const CHIPS_LEFT: f32 = 251.0;
pub(crate) const CHIPS_TOP: f32 = 158.0;
pub(crate) const CHIPS_WIDTH: f32 = 236.0;
pub(crate) const CHIPS_GAP: f32 = 5.0;
pub(crate) const CHIP_HEIGHT: f32 = 20.0;
pub(crate) const CHIP_PAD: f32 = 8.0;
pub(crate) const CHIP_RADIUS: f32 = 6.0;
pub(crate) const CHIP_GAP: f32 = 5.0;
pub(crate) const CHIP_TEXT_SIZE: f32 = 11.0;
pub(crate) const CHIP_TRACKING_EM: f32 = 0.06;
pub(crate) const CHIP_ICON: f32 = 10.0;
pub(crate) const CHIP_FILL: f32 = 0.2;
pub(crate) const CONTEXT_FILL: f32 = 0.28;
pub(crate) const FULL_COMBO_FILL: Rgb = Rgb(243, 197, 77);
pub(crate) const FULL_COMBO_FILL_ALPHA: f32 = 0.85;
pub(crate) const FULL_COMBO_TEXT_COLOR: Rgb = Rgb(74, 46, 4);
pub(crate) const CHIP_BACKDROP_BLUR: f32 = 8.0;
pub(crate) const CHIP_BACKDROP_SATURATE: f32 = 1.4;
pub(crate) const CHIP_SHADOW: Shadow = Shadow {
    y: 2.0,
    blur: 6.0,
    alpha: 0.2,
};
/// Difficulty chips: the colour at 78 %; one present but not shown at 26 % over black at 0.2, its text at 0.7.
pub(crate) const DIFFICULTY_FILL: f32 = 0.78;
pub(crate) const DIFFICULTY_OFF_MIX: f32 = 0.26;
pub(crate) const DIFFICULTY_OFF_BACK: f32 = 0.2;
pub(crate) const DIFFICULTY_OFF_TEXT_OPACITY: f32 = 0.7;
pub(crate) const DIFFICULTY_STAR: f32 = 9.0;
pub(crate) const DIFFICULTY_STAR_MARGIN: f32 = -2.0;
/// The Maps icon at 1.4 em: larger than the other chip icons, into negative margins.
pub(crate) const MAP_ICON_SCALE: f32 = 17.0 / 12.0;
pub(crate) const MAP_ICON_MARGIN: f32 = -2.0;

/// The line height (in ems) of elements without their own.
pub(crate) const LINE_HEIGHT: f32 = 1.4;

/// A small caps label above a block.
pub(crate) const KICKER_TEXT_SIZE: f32 = 11.0;
pub(crate) const KICKER_TRACKING_EM: f32 = 0.16;
pub(crate) const KICKER_ALPHA: f32 = 0.72;
pub(crate) const KICKER_ICON: f32 = 11.0;
pub(crate) const KICKER_GAP: f32 = 6.0;
pub(crate) const SMALL_SHADOWS: [Shadow; 1] = [Shadow {
    y: 1.0,
    blur: 2.0,
    alpha: 0.45,
}];

/// The other cards' column on the right, its items centred and `INFO_GAP` apart.
pub(crate) const INFO: Area = Area {
    left: 251.0,
    top: 40.0,
    width: 236.0,
    height: 160.0,
};
pub(crate) const INFO_GAP: f32 = 7.0;

pub(crate) const SONG: Area = Area {
    left: 21.0,
    top: 203.0,
    width: 470.0,
    height: 50.0,
};
pub(crate) const SONG_LINE_HEIGHT: f32 = 1.1;
pub(crate) const SONG_SIZES: (f32, f32) = (30.0, 19.0);
pub(crate) const SONG_FIT_WIDTH: f32 = 466.0;
pub(crate) const SONG_TWO_LINE_SIZE: f32 = 17.0;

#[derive(Clone, Copy)]
pub(crate) struct Area {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl Area {
    pub(crate) fn center_x(&self) -> f32 {
        self.left + self.width / 2.0
    }

    pub(crate) fn center_y(&self) -> f32 {
        self.top + self.height / 2.0
    }
}

/// A shadow: a black copy moved down by `y` and blurred by `blur` (twice the deviation).
pub(crate) struct Shadow {
    pub(crate) y: f32,
    pub(crate) blur: f32,
    pub(crate) alpha: f32,
}

/// The card at `width` device px: its height and the device px per CSS px.
#[derive(Clone, Copy)]
pub(crate) struct View {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale: f32,
}

impl View {
    pub(crate) fn new(width: u32) -> View {
        View {
            width,
            height: (width as f32 * HEIGHT / WIDTH).round() as u32,
            scale: width as f32 / WIDTH,
        }
    }

    pub(crate) fn px(&self, css: f32) -> f32 {
        css * self.scale
    }

    /// The card's height in CSS px (268 up to the rounding of the device height).
    pub(crate) fn css_height(&self) -> f32 {
        self.height as f32 / self.scale
    }
}
