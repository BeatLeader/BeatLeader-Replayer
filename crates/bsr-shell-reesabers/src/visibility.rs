use bsr_shell_core::json::{object, Json, Object};

use crate::tables::{VISIBILITY_FLAGS, VISIBILITY_MODES};
use crate::values::{bool_or, field, is_integer, is_object, number_or};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VisibilityMode {
    #[default]
    Simple,
    Advanced,
}

impl VisibilityMode {
    pub const ALL: [VisibilityMode; 2] = [VisibilityMode::Simple, VisibilityMode::Advanced];

    pub fn from_index(index: usize) -> Option<VisibilityMode> {
        VisibilityMode::ALL.get(index).copied()
    }

    pub fn name(self) -> &'static str {
        VISIBILITY_MODES[self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisibilityFlag {
    Hmd,
    Desktop,
    Reflections,
    InGame,
    InMenu,
    InVr,
    InFpfc,
}

impl VisibilityFlag {
    pub const ALL: [VisibilityFlag; 7] = [
        VisibilityFlag::Hmd,
        VisibilityFlag::Desktop,
        VisibilityFlag::Reflections,
        VisibilityFlag::InGame,
        VisibilityFlag::InMenu,
        VisibilityFlag::InVr,
        VisibilityFlag::InFpfc,
    ];

    pub fn key(self) -> &'static str {
        VISIBILITY_FLAGS[self as usize].0
    }

    pub fn label(self) -> &'static str {
        VISIBILITY_FLAGS[self as usize].1
    }

    /// Shown only where it changes what the viewer draws: replays have no menus and are all played in VR (the
    /// player sends no FPFC); the mod reads only an effect's layer and whether it shows, and the drawn effects'
    /// sparkles never show in mirrors.
    pub fn shown(self, mode: VisibilityMode, of: VisibilityOf) -> bool {
        let simple = mode == VisibilityMode::Simple;
        match self {
            VisibilityFlag::Hmd | VisibilityFlag::Desktop => simple,
            VisibilityFlag::Reflections => simple && of == VisibilityOf::Group,
            VisibilityFlag::InGame | VisibilityFlag::InVr => of == VisibilityOf::Group,
            VisibilityFlag::InMenu | VisibilityFlag::InFpfc => false,
        }
    }
}

/// Whose visibility settings: a group's or a base game effect's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisibilityOf {
    Group,
    Effect,
}

impl VisibilityOf {
    pub const ALL: [VisibilityOf; 2] = [VisibilityOf::Group, VisibilityOf::Effect];

    pub fn key(self) -> &'static str {
        match self {
            VisibilityOf::Group => "group",
            VisibilityOf::Effect => "effect",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Visibility {
    pub mode: VisibilityMode,
    pub hmd: bool,
    pub desktop: bool,
    pub reflections: bool,
    /// None: the mod's default (Saber).
    pub layer_override: Option<u8>,
    pub in_game: bool,
    pub in_menu: bool,
    pub in_vr: bool,
    pub in_fpfc: bool,
}

impl Visibility {
    pub const EVERYTHING: Visibility = Visibility {
        mode: VisibilityMode::Simple,
        hmd: true,
        desktop: true,
        reflections: true,
        layer_override: None,
        in_game: true,
        in_menu: true,
        in_vr: true,
        in_fpfc: true,
    };

    pub fn normalize(visibility: Option<&Json>) -> Visibility {
        let Some(visibility) = visibility.filter(|visibility| is_object(visibility)) else {
            return Visibility::EVERYTHING;
        };
        let defaults = Visibility::EVERYTHING;
        let visibility = Some(visibility);
        let layer = number_or(field(visibility, "layerOverride"), f64::NAN);
        Visibility {
            mode: if field(visibility, "mode") == Some(&Json::Num(1.0)) {
                VisibilityMode::Advanced
            } else {
                VisibilityMode::Simple
            },
            hmd: bool_or(field(visibility, "hmd"), defaults.hmd),
            desktop: bool_or(field(visibility, "desktop"), defaults.desktop),
            reflections: bool_or(field(visibility, "reflections"), defaults.reflections),
            layer_override: (is_integer(layer) && (0.0..=31.0).contains(&layer))
                .then_some(layer as u8),
            in_game: bool_or(field(visibility, "inGame"), defaults.in_game),
            in_menu: bool_or(field(visibility, "inMenu"), defaults.in_menu),
            in_vr: bool_or(field(visibility, "inVR"), defaults.in_vr),
            in_fpfc: bool_or(field(visibility, "inFPFC"), defaults.in_fpfc),
        }
    }

    pub(crate) fn entries(&self) -> Object {
        object([
            ("mode", Json::Num(f64::from(self.mode as u8))),
            ("hmd", Json::Bool(self.hmd)),
            ("desktop", Json::Bool(self.desktop)),
            ("reflections", Json::Bool(self.reflections)),
            (
                "layerOverride",
                self.layer_override
                    .map_or(Json::Null, |layer| Json::Num(f64::from(layer))),
            ),
            ("inGame", Json::Bool(self.in_game)),
            ("inMenu", Json::Bool(self.in_menu)),
            ("inVR", Json::Bool(self.in_vr)),
            ("inFPFC", Json::Bool(self.in_fpfc)),
        ])
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.entries())
    }

    pub fn flag(&self, flag: VisibilityFlag) -> bool {
        match flag {
            VisibilityFlag::Hmd => self.hmd,
            VisibilityFlag::Desktop => self.desktop,
            VisibilityFlag::Reflections => self.reflections,
            VisibilityFlag::InGame => self.in_game,
            VisibilityFlag::InMenu => self.in_menu,
            VisibilityFlag::InVr => self.in_vr,
            VisibilityFlag::InFpfc => self.in_fpfc,
        }
    }

    pub fn flag_mut(&mut self, flag: VisibilityFlag) -> &mut bool {
        match flag {
            VisibilityFlag::Hmd => &mut self.hmd,
            VisibilityFlag::Desktop => &mut self.desktop,
            VisibilityFlag::Reflections => &mut self.reflections,
            VisibilityFlag::InGame => &mut self.in_game,
            VisibilityFlag::InMenu => &mut self.in_menu,
            VisibilityFlag::InVr => &mut self.in_vr,
            VisibilityFlag::InFpfc => &mut self.in_fpfc,
        }
    }

    pub fn shown_flags(&self, of: VisibilityOf) -> impl Iterator<Item = VisibilityFlag> + '_ {
        VisibilityFlag::ALL
            .into_iter()
            .filter(move |flag| flag.shown(self.mode, of))
    }
}
