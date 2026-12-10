use crate::wire::{Reader, Wire};
use crate::Result;

/// ReeSabers' EquipCategory.
pub mod category {
    pub const SABERS: u8 = 0;
    pub const CONTROLLERS: u8 = 1;
    pub const MENU: u8 = 2;
    pub const PLATFORM: u8 = 3;
    pub const HEADSET: u8 = 4;
    pub const NOTES: u8 = 5;
    pub const BOMBS: u8 = 6;
}

/// BeatLeader's profile setups.
pub const MAX_GROUPS: u8 = 4;

/// EquippedPresets.Get(category, hand); `hand` 0 for Platform, Headset and Bombs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Slot {
    pub category: u8,
    pub hand: u8,
    pub index: u8,
}
wire_struct!(Slot {
    category,
    hand,
    index
});

/// ColorControllerSettings (`ty`: ColorTransformType, `color_source`: NotesColorSource).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSettings {
    pub ty: u8,
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
    pub hue_shift_per_second: f32,
    pub fake_glow_multiplier: f32,
    pub color_source: u8,
}
wire_struct!(ColorSettings {
    ty,
    hue,
    saturation,
    value,
    hue_shift_per_second,
    fake_glow_multiplier,
    color_source
});

impl ColorSettings {
    /// ColorControllerSettings.Identity.
    pub const IDENTITY: ColorSettings = ColorSettings {
        ty: 0,
        hue: 0.0,
        saturation: 1.0,
        value: 1.0,
        hue_shift_per_second: 0.0,
        fake_glow_multiplier: 1.0,
        color_source: 0,
    };
}

impl Default for ColorSettings {
    fn default() -> ColorSettings {
        ColorSettings::IDENTITY
    }
}

/// TweaksConfig multipliers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tweaks {
    pub scale: f32,
    pub thickness: f32,
    pub blur: f32,
    pub trail_length: f32,
    pub trail_width: f32,
    pub particles_count: f32,
    pub distortion: f32,
}
wire_struct!(Tweaks {
    scale,
    thickness,
    blur,
    trail_length,
    trail_width,
    particles_count,
    distortion
});

impl Tweaks {
    /// TweaksConfig.Identity.
    pub const IDENTITY: Tweaks = Tweaks {
        scale: 1.0,
        thickness: 1.0,
        blur: 1.0,
        trail_length: 1.0,
        trail_width: 1.0,
        particles_count: 1.0,
        distortion: 1.0,
    };
}

impl Default for Tweaks {
    fn default() -> Tweaks {
        Tweaks::IDENTITY
    }
}

/// VisibilitySettings; `layer_override` None: Saber, the mod's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visibility {
    pub mode: u8,
    pub hmd: bool,
    pub desktop: bool,
    pub reflections: bool,
    pub layer_override: Option<u8>,
    pub in_game: bool,
    pub in_menu: bool,
    pub in_vr: bool,
    pub in_fpfc: bool,
}
wire_struct!(Visibility {
    mode,
    hmd,
    desktop,
    reflections,
    layer_override,
    in_game,
    in_menu,
    in_vr,
    in_fpfc
});

impl Visibility {
    /// VisibilitySettings.Everything.
    pub const EVERYTHING: Visibility = Visibility {
        mode: 0,
        hmd: true,
        desktop: true,
        reflections: true,
        layer_override: None,
        in_game: true,
        in_menu: true,
        in_vr: true,
        in_fpfc: true,
    };

    /// VisibilitySettings.Nothing.
    pub const NOTHING: Visibility = Visibility {
        hmd: false,
        desktop: false,
        reflections: false,
        ..Visibility::EVERYTHING
    };
}

impl Default for Visibility {
    fn default() -> Visibility {
        Visibility::EVERYTHING
    }
}

/// ModuleGroupConfig without its preset (BeatLeader's SetupDocument group).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroupSettings {
    pub color: ColorSettings,
    pub tweaks: Tweaks,
    pub ignore_smoothing: bool,
    pub visibility: Visibility,
}
wire_struct!(GroupSettings {
    color,
    tweaks,
    ignore_smoothing,
    visibility
});

impl GroupSettings {
    /// The mod's identity colored like the same hand's notes (no setup given).
    pub fn notes_color() -> GroupSettings {
        GroupSettings {
            color: ColorSettings {
                ty: 3,
                ..ColorSettings::IDENTITY
            },
            ..GroupSettings::default()
        }
    }
}

/// VanillaVisibilityMode.
pub mod vanilla_mode {
    pub const AUTO: u8 = 0;
    pub const SHOW: u8 = 1;
    pub const HIDE: u8 = 2;
    pub const CUSTOM: u8 = 3;
}

/// A base game part's Vanilla*Mode ([`vanilla_mode`]) and Vanilla*Visibility (Custom's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VanillaSetting {
    pub mode: u8,
    pub visibility: Visibility,
}
wire_struct!(VanillaSetting { mode, visibility });

/// The player's PreferencesConfig (ReeSabers.json) as far as the module reads it: per
/// [`crate::vanilla_effect`], its setting. Neither a setup nor a replay carries it; the default is
/// the mod's (Auto, Everything).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preferences {
    pub effects: [VanillaSetting; crate::vanilla_effect::COUNT],
}
wire_struct!(Preferences { effects });
