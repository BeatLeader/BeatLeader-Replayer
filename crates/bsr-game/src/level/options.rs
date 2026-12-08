use crate::level::mapping_extensions::Me;
use bsr_format::LoadedMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JumpSetting {
    /// BeatLeader's recorded jump distance when > 5: a fixed half jump duration JD / (2 · base NJS)
    Replay,
    /// The map's dynamic jump (BeatOffset with the difficulty's offset).
    Map,
    Distance(f32),
    /// The game's Dynamic note jump: BeatOffset(the difficulty's offset + the player's).
    BeatOffset(f32),
    /// The game's Static note jump: a fixed half jump duration in seconds.
    Duration(f32),
}

#[derive(Clone)]
pub struct Options {
    pub jump: JumpSetting,
    pub apply_modifiers: bool,
    pub mirror: Option<bool>,
    pub cut_history: f32,
    /// pcref harness only: a capture freeze
    pub harness_freeze: Option<HarnessFreeze>,
    /// Chroma's player settings; the default is the mod's (all off).
    pub chroma: ChromaSettings,
    pub preview: bool,
    /// A map preview's Zen Mode (BeatmapDataZenModeTransform).
    pub zen: Option<crate::replay::preview::ZenMode>,
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Options");
        d.field("jump", &self.jump)
            .field("apply_modifiers", &self.apply_modifiers)
            .field("mirror", &self.mirror)
            .field("cut_history", &self.cut_history)
            .field("harness_freeze", &self.harness_freeze);
        if self.chroma != ChromaSettings::default() {
            d.field("chroma", &self.chroma);
        }
        if self.preview {
            d.field("preview", &self.preview);
        }
        if let Some(zen) = &self.zen {
            d.field("zen", zen);
        }
        d.finish()
    }
}

/// A pcref capture freeze (see [`Options::harness_freeze`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HarnessFreeze {
    pub time: f32,
    /// NoteJump updates at the frozen time before the state of interest.
    pub frames: u32,
    /// A rewound capture (BeatLeader Rewind) re-created the live notes
    pub rewound: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            jump: JumpSetting::Replay,
            apply_modifiers: true,
            mirror: None,
            cut_history: 1.0,
            harness_freeze: None,
            chroma: ChromaSettings::default(),
            preview: false,
            zen: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modifiers {
    pub no_arrows: bool,
    pub no_bombs: bool,
    pub no_obstacles: bool,
    pub small_cubes: bool,
    pub disappearing_arrows: bool,
    pub ghost_notes: bool,
}

impl Modifiers {
    pub fn parse(s: &str) -> Modifiers {
        let has = |m: &str| s.split(',').any(|x| x.trim() == m);
        Modifiers {
            no_arrows: has("NA"),
            no_bombs: has("NB"),
            no_obstacles: has("NO"),
            small_cubes: has("SC"),
            disappearing_arrows: has("DA"),
            ghost_notes: has("GN"),
        }
    }
}

/// NoteVisualModifierType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualModifier {
    Normal,
    DisappearingArrow,
    Ghost,
}

/// Chroma's player settings (its gameplay setup tab), read when the level starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChromaSettings {
    /// Disable Chroma Events: only a difficulty that REQUIRES "Chroma" still runs it.
    pub events_disabled: bool,
    /// Disable Environment Enhancements: no `environment`
    pub environment_disabled: bool,
    /// Disable Note Coloring: color notes and chain links skip their static Chroma color
    pub note_colors_disabled: bool,
}

/// Which mods the difficulty activates
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub noodle: bool,
    pub chroma: bool,
    /// Disable Note Coloring on a Chroma difficulty.
    pub no_note_colors: bool,
    pub me: Me,
}

impl std::fmt::Debug for Mods {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut d = f.debug_struct("Mods");
        d.field("noodle", &self.noodle)
            .field("chroma", &self.chroma);
        if self.no_note_colors {
            d.field("no_note_colors", &self.no_note_colors);
        }
        if self.me.installed {
            d.field("me", &self.me);
        }
        d.finish()
    }
}

impl Mods {
    pub fn of(map: &LoadedMap, chroma: &ChromaSettings) -> Mods {
        let req = map.difficulty.requirements(map.info.format);
        let sug = map.difficulty.suggestions(map.info.format);
        let on = Self::chroma_runs(&req, &sug, chroma);
        Mods {
            noodle: req.iter().any(|s| s == "Noodle Extensions"),
            chroma: on,
            no_note_colors: on && chroma.note_colors_disabled,
            me: Me::of(&req),
        }
    }

    /// Chroma's FeaturesModule.Condition: "Chroma" required, or suggested
    pub fn chroma_runs(
        requirements: &[String],
        suggestions: &[String],
        chroma: &ChromaSettings,
    ) -> bool {
        let legacy = |l: &[String]| l.iter().any(|s| s == "Chroma Lighting Events");
        let offered = suggestions.iter().any(|s| s == "Chroma")
            || legacy(requirements)
            || legacy(suggestions);
        requirements.iter().any(|s| s == "Chroma") || (offered && !chroma.events_disabled)
    }

    pub fn heck(self) -> bool {
        self.noodle || self.chroma
    }
}
