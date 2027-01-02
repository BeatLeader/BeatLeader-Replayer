use bsr_shell_core::json::Json;
use bsr_shell_core::settings::text;
use bsr_shell_core::settings::trails::TrailStyle;

use super::ModelKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    SaberLeft,
    SaberRight,
    TrailLeft,
    TrailRight,
    Notes,
    Bombs,
    Debris,
    Wall,
}

impl Part {
    pub const ALL: [Part; 8] = [
        Part::SaberLeft,
        Part::SaberRight,
        Part::TrailLeft,
        Part::TrailRight,
        Part::Notes,
        Part::Bombs,
        Part::Debris,
        Part::Wall,
    ];

    pub fn bit(self) -> u32 {
        1 << self as u32
    }

    pub fn of(kind: ModelKind) -> &'static [Part] {
        match kind {
            ModelKind::Saber => &Part::ALL[0..4],
            ModelKind::Note => &Part::ALL[4..7],
            ModelKind::Wall => &Part::ALL[7..8],
        }
    }

    pub fn kind(self) -> ModelKind {
        match self {
            Part::SaberLeft | Part::SaberRight | Part::TrailLeft | Part::TrailRight => {
                ModelKind::Saber
            }
            Part::Notes | Part::Bombs | Part::Debris => ModelKind::Note,
            Part::Wall => ModelKind::Wall,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Part::SaberLeft => "saberLeft",
            Part::SaberRight => "saberRight",
            Part::TrailLeft => "trailLeft",
            Part::TrailRight => "trailRight",
            Part::Notes => "notes",
            Part::Bombs => "bombs",
            Part::Debris => "debris",
            Part::Wall => "wall",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Part::SaberLeft => "Left saber",
            Part::SaberRight => "Right saber",
            Part::TrailLeft => "Left trail",
            Part::TrailRight => "Right trail",
            Part::Notes => "Notes",
            Part::Bombs => "Bombs",
            Part::Debris => "Debris",
            Part::Wall => "Walls",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Part::SaberLeft => "customSaberLeft",
            Part::SaberRight => "customSaberRight",
            Part::TrailLeft => "customTrailLeft",
            Part::TrailRight => "customTrailRight",
            Part::Notes => "customNote",
            Part::Bombs => "customBomb",
            Part::Debris => "customDebris",
            Part::Wall => "customWall",
        }
    }

    pub fn owner(self) -> Option<Part> {
        match self {
            Part::TrailLeft => Some(Part::SaberLeft),
            Part::TrailRight => Some(Part::SaberRight),
            Part::Bombs | Part::Debris => Some(Part::Notes),
            _ => None,
        }
    }

    pub fn reesabers_lists(self) -> &'static [&'static str] {
        match self {
            Part::SaberLeft => &["leftSabers"],
            Part::SaberRight => &["rightSabers"],
            Part::Notes => &["leftNotes", "rightNotes"],
            Part::Bombs => &["bombs"],
            _ => &[],
        }
    }

    pub fn parse(id: &str) -> Option<Part> {
        Part::ALL.into_iter().find(|part| part.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModelRef {
    None,
    Library(String),
    BeatMods(u64),
    Url(String),
    /// A converted model behind a site's own key (docs/custom_sabers.md, Sealed sabers): the URL that describes it.
    Sealed(String),
}

const BEATMODS_PREFIX: &str = "beatmods:";
const SEALED_PREFIX: &str = "sealed:";

fn is_md5(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

impl ModelRef {
    pub fn parse(text: &str) -> ModelRef {
        let text = text.trim();
        if text.is_empty() {
            return ModelRef::None;
        }
        if is_md5(text) {
            return ModelRef::Library(text.to_ascii_lowercase());
        }
        if let Some(id) = text.strip_prefix(BEATMODS_PREFIX) {
            if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(id) = id.parse() {
                    return ModelRef::BeatMods(id);
                }
            }
        }
        if let Some(url) = text.strip_prefix(SEALED_PREFIX) {
            return ModelRef::Sealed(url.to_owned());
        }
        ModelRef::Url(text.to_owned())
    }

    pub fn text(&self) -> String {
        match self {
            ModelRef::None => String::new(),
            ModelRef::Library(md5) => md5.clone(),
            ModelRef::BeatMods(id) => format!("{BEATMODS_PREFIX}{id}"),
            ModelRef::Url(url) => url.clone(),
            ModelRef::Sealed(url) => format!("{SEALED_PREFIX}{url}"),
        }
    }

    pub fn is_none(&self) -> bool {
        *self == ModelRef::None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Model(ModelRef),
    Own,
    Game,
    Style(TrailStyle),
}

pub const GAME: &str = "game";

impl Choice {
    pub fn parse(part: Part, text: &str) -> Choice {
        let text = text.trim();
        match part {
            Part::TrailLeft | Part::TrailRight => {
                if text.is_empty() {
                    return Choice::Own;
                }
                if let Some(style) = TrailStyle::read(text) {
                    return Choice::Style(style);
                }
            }
            Part::Bombs | Part::Debris => match text {
                "" => return Choice::Own,
                GAME => return Choice::Game,
                _ => {}
            },
            _ => {}
        }
        Choice::Model(ModelRef::parse(text))
    }

    pub fn text(&self) -> String {
        match self {
            Choice::Model(source) => source.text(),
            Choice::Own => String::new(),
            Choice::Game => GAME.into(),
            Choice::Style(style) => style.id().into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileKey {
    pub kind: ModelKind,
    pub source: ModelRef,
}

impl FileKey {
    pub(super) fn is_saber_url(&self) -> bool {
        self.kind == ModelKind::Saber
            && matches!(self.source, ModelRef::Url(_) | ModelRef::Sealed(_))
    }
}

pub const APPLY_PLAYER_SETTINGS: &str = "applyPlayerSettings";
pub const PLAYER_SABER: &str = "playerSaber";

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub enabled: [bool; 3],
    pub choices: [Choice; 8],
}

impl Selection {
    pub fn read(get: &dyn Fn(&str) -> Option<Json>) -> Selection {
        Selection {
            enabled: ModelKind::ALL.map(|kind| get(kind.enabled_key()).is_some_and(|v| v.truthy())),
            choices: Part::ALL.map(|part| Choice::parse(part, &text(get(part.key()).as_ref()))),
        }
    }

    /// As `read`, with the saber a replay names for its player (a TournamentAssistant player's shared one) in both hands
    /// while the viewer uses no custom sabers of their own and lets the player's settings and saber apply.
    pub fn read_recorded(
        get: &dyn Fn(&str) -> Option<Json>,
        recorded: Option<&str>,
    ) -> (Selection, bool) {
        let mut selection = Selection::read(get);
        let on = |key: &str| get(key).is_some_and(|v| v.truthy());
        let applies =
            !selection.enabled(ModelKind::Saber) && on(APPLY_PLAYER_SETTINGS) && on(PLAYER_SABER);
        let Some(source) = recorded.filter(|source| applies && !source.is_empty()) else {
            return (selection, false);
        };

        selection.enabled[ModelKind::Saber as usize] = true;
        for part in Part::of(ModelKind::Saber) {
            selection.choices[*part as usize] = match part.owner() {
                Some(_) => Choice::Own,
                None => Choice::Model(ModelRef::parse(source)),
            };
        }
        (selection, true)
    }

    pub fn enabled(&self, kind: ModelKind) -> bool {
        self.enabled[kind as usize]
    }

    pub fn choice(&self, part: Part) -> &Choice {
        &self.choices[part as usize]
    }

    pub fn wanted(&self) -> [Option<FileKey>; 8] {
        let main = |part: Part| match self.choice(part) {
            Choice::Model(source) if !source.is_none() => Some(source.clone()),
            _ => None,
        };
        Part::ALL.map(|part| {
            if !self.enabled(part.kind()) {
                return None;
            }
            let source = match self.choice(part) {
                Choice::Own => main(part.owner()?),
                Choice::Game | Choice::Style(_) => None,
                Choice::Model(_) => main(part),
            }?;
            Some(FileKey {
                kind: part.kind(),
                source,
            })
        })
    }
}
