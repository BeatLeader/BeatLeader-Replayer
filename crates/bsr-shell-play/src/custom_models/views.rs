use bsr_shell_core::json::Json;
use bsr_shell_core::settings::trails::TrailStyle;

use super::beatmods;
use super::library::{size_text, Library};
use super::selection::{Choice, ModelRef, Part, Selection, GAME};
use super::session::{default_name, Models, PartView};
use super::{FileKey, ModelKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
}

fn option(value: &str, label: &str) -> ChoiceOption {
    ChoiceOption {
        value: value.to_owned(),
        label: label.to_owned(),
    }
}

impl Part {
    pub fn title(self) -> &'static str {
        match self {
            Part::SaberLeft => "The model the left hand holds.",
            Part::SaberRight => "The model the right hand holds.",
            Part::TrailLeft => {
                "The left saber's trail: its model's own, a trail type, or another model's."
            }
            Part::TrailRight => {
                "The right saber's trail: its model's own, a trail type, or another model's."
            }
            Part::Notes => "The model of notes and chains.",
            Part::Bombs => "The bombs: the note model's own, the game's, or another model's.",
            Part::Debris => "The cut halves: the note model's own, the game's, or another model's.",
            Part::Wall => "The model of walls.",
        }
    }

    fn fixed_options(self) -> Vec<ChoiceOption> {
        match self {
            Part::SaberLeft | Part::SaberRight => vec![option("", "Game saber")],
            Part::TrailLeft | Part::TrailRight => std::iter::once(option("", "Saber's own"))
                .chain(TrailStyle::ALL.map(|style| option(style.id(), style.label())))
                .collect(),
            Part::Notes => vec![option("", "Game notes")],
            Part::Bombs => vec![option("", "From the notes"), option(GAME, "Game bombs")],
            Part::Debris => vec![option("", "From the notes"), option(GAME, "Game debris")],
            Part::Wall => vec![option("", "Game walls")],
        }
    }
}

pub fn choice_options(part: Part, library: &Library, view: &PartView) -> Vec<ChoiceOption> {
    let kind = part.kind();
    let mut options = part.fixed_options();
    for entry in library.of_kind(kind) {
        options.push(ChoiceOption {
            value: entry.source().text(),
            label: entry.display_name(),
        });
    }
    let current = Choice::parse(part, &view.choice).text();
    if !options.iter().any(|o| o.value == current) {
        let source = ModelRef::parse(&current);
        let label = if view.name.is_empty() {
            default_name(&FileKey { kind, source })
        } else {
            view.name.clone()
        };
        options.push(ChoiceOption {
            value: current,
            label,
        });
    }
    options
}

pub fn choice_settings(part: Part, value: &str) -> Vec<(&'static str, Json)> {
    let choice = Choice::parse(part, value);
    let mut out = vec![(part.key(), Json::str(&choice.text()))];
    if matches!(choice, Choice::Model(_)) {
        out.push((part.kind().enabled_key(), Json::Bool(true)));
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseButton {
    pub label: &'static str,
    pub title: &'static str,
    pub parts: &'static [Part],
}

pub fn add_button(kind: ModelKind) -> usize {
    match kind {
        ModelKind::Saber => 2,
        _ => 0,
    }
}

pub fn use_buttons(kind: ModelKind) -> &'static [UseButton] {
    match kind {
        ModelKind::Saber => &[
            UseButton {
                label: "Left",
                title: "Use for the left saber",
                parts: &[Part::SaberLeft],
            },
            UseButton {
                label: "Right",
                title: "Use for the right saber",
                parts: &[Part::SaberRight],
            },
            UseButton {
                label: "Both",
                title: "Use for both sabers",
                parts: &[Part::SaberLeft, Part::SaberRight],
            },
            UseButton {
                label: "Trail",
                title: "Use its trails on both sabers",
                parts: &[Part::TrailLeft, Part::TrailRight],
            },
        ],
        ModelKind::Note => &[
            UseButton {
                label: "Notes",
                title: "Use for the notes",
                parts: &[Part::Notes],
            },
            UseButton {
                label: "Bombs",
                title: "Use its bombs",
                parts: &[Part::Bombs],
            },
            UseButton {
                label: "Debris",
                title: "Use its debris",
                parts: &[Part::Debris],
            },
        ],
        ModelKind::Wall => &[UseButton {
            label: "Use",
            title: "Use for the walls",
            parts: &[Part::Wall],
        }],
    }
}

impl UseButton {
    pub fn settings(&self, source: &ModelRef) -> Vec<(&'static str, Json)> {
        let mut out: Vec<(&'static str, Json)> = self
            .parts
            .iter()
            .map(|part| (part.key(), Json::str(&source.text())))
            .collect();
        if let Some(part) = self.parts.first() {
            out.push((part.kind().enabled_key(), Json::Bool(true)));
        }
        out
    }

    pub fn active(&self, selection: &Selection, source: &ModelRef) -> bool {
        self.parts.iter().all(|part| {
            selection.enabled(part.kind())
                && *selection.choice(*part) == Choice::Model(source.clone())
        })
    }
}

fn beatmods_page(library: &Library, key: &FileKey) -> Option<String> {
    let id = match &key.source {
        ModelRef::BeatMods(id) => *id,
        source => library.find(key.kind, source)?.beatmods.as_ref()?.id,
    };
    Some(beatmods::page_url(id))
}

pub fn entry_uses(selection: &Selection, kind: ModelKind, source: &ModelRef) -> Vec<Part> {
    let key = FileKey {
        kind,
        source: source.clone(),
    };
    let wanted = selection.wanted();
    Part::of(kind)
        .iter()
        .copied()
        .filter(|part| wanted[*part as usize].as_ref() == Some(&key))
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct EntryView {
    pub md5: String,
    pub source: ModelRef,
    pub name: String,
    pub sub: String,
    pub icon: String,
    pub uses: String,
    pub error: String,
    pub active: Vec<bool>,
    pub page: Option<String>,
}

pub fn entry_views(models: &Models, library: &Library, kind: ModelKind) -> Vec<EntryView> {
    let selection = models.selection();
    library
        .of_kind(kind)
        .map(|entry| {
            let source = entry.source();
            let author = entry.display_author();
            let size = size_text(entry.size);
            let sub = if author.is_empty() {
                size
            } else {
                format!("by {author} · {size}")
            };
            let uses: Vec<&str> = entry_uses(selection, kind, &source)
                .into_iter()
                .map(Part::label)
                .collect();
            EntryView {
                md5: entry.md5.clone(),
                name: entry.display_name(),
                sub,
                icon: entry.icon().unwrap_or_default().to_owned(),
                uses: uses.join(", "),
                error: models
                    .error_of(kind, &source)
                    .unwrap_or_default()
                    .to_owned(),
                active: use_buttons(kind)
                    .iter()
                    .map(|b| b.active(selection, &source))
                    .collect(),
                page: entry.beatmods.as_ref().map(|b| beatmods::page_url(b.id)),
                source,
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct PartRow {
    pub view: PartView,
    pub options: Vec<ChoiceOption>,
    pub page: Option<String>,
}

pub fn part_rows(models: &Models, library: &Library, kind: ModelKind) -> Vec<PartRow> {
    let wanted = models.selection().wanted();
    models
        .parts(kind)
        .into_iter()
        .map(|view| PartRow {
            options: choice_options(view.part, library, &view),
            page: wanted[view.part as usize]
                .as_ref()
                .filter(|_| !view.line.is_empty())
                .and_then(|key| beatmods_page(library, key)),
            view,
        })
        .collect()
}
