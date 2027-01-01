use bsr_shell_core::json::{Json, Object};

use super::{File, Models, Progress, Stage};
use crate::custom_models::selection::{FileKey, ModelRef, Part};
use crate::custom_models::{percent_decode, ModelKind, ModelState};

impl File {
    fn model(&self) -> Option<&Json> {
        self.report.get("model").filter(|m| m.truthy())
    }

    fn name(&self) -> String {
        report_text(self.model(), "name")
            .or_else(|| Some(self.info.name.clone()).filter(|n| !n.is_empty()))
            .unwrap_or_else(|| default_name(&self.key))
    }

    fn author(&self) -> String {
        report_text(self.model(), "author").unwrap_or_else(|| self.info.author.clone())
    }

    fn supplies(&self) -> u32 {
        match self.report.get("supplies").and_then(Json::as_f64) {
            Some(mask) => mask as u32,
            None => {
                let bomb = self
                    .model()
                    .and_then(|m| m.get("bomb"))
                    .is_some_and(Json::truthy);
                Part::of(self.key.kind)
                    .iter()
                    .filter(|p| **p != Part::Bombs || bomb)
                    .fold(0, |mask, p| mask | p.bit())
            }
        }
    }

    fn trails(&self, hand: usize) -> Option<u32> {
        let trails = self.report.get("trails")?.as_array()?;
        trails.get(hand)?.as_f64().map(|n| n as u32)
    }

    fn untranslated(&self) -> bool {
        self.report
            .get("stats")
            .and_then(|s| s.get("programs_failed"))
            .is_some_and(Json::truthy)
    }
}

fn report_text(model: Option<&Json>, key: &str) -> Option<String> {
    model?
        .get(key)
        .filter(|v| v.truthy())
        .map(Json::to_js_string)
}

pub fn report_names(report: &Json) -> (String, String) {
    let model = report.get("model").filter(|m| m.truthy());
    (
        report_text(model, "name").unwrap_or_default(),
        report_text(model, "author").unwrap_or_default(),
    )
}

pub fn default_name(key: &FileKey) -> String {
    match &key.source {
        ModelRef::None => String::new(),
        ModelRef::Library(_) => format!("a kept {}", key.kind.id()),
        ModelRef::BeatMods(id) => format!("BeatMods {} {id}", key.kind.id()),
        ModelRef::Url(url) => url_name(url).unwrap_or_else(|| key.kind.unnamed()),
        ModelRef::Sealed(_) => key.kind.unnamed(),
    }
}

pub fn url_name(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let rest = path.split_once("://").map_or(path, |(_, rest)| rest);
    let (_, path) = rest.split_once('/')?;
    let last = path.rsplit('/').next()?;
    let name = percent_decode(last);
    (!name.is_empty()).then_some(name)
}

#[derive(Clone, Debug, PartialEq)]
pub struct PartView {
    pub part: Part,
    pub choice: String,
    pub state: ModelState,
    pub name: String,
    pub author: String,
    pub icon: String,
    pub line: String,
    pub error: bool,
}

impl Models {
    fn drawing(&self, part: Part) -> Option<&File> {
        let slot = self.drawn[part as usize]?;
        let id = self.slots[slot]?;
        self.files.iter().find(|f| f.id == id)
    }

    pub fn part(&self, part: Part) -> PartView {
        let choice = self.selection.choice(part).text();
        let mut view = PartView {
            part,
            choice,
            state: ModelState::Default,
            name: String::new(),
            author: String::new(),
            icon: String::new(),
            line: String::new(),
            error: false,
        };
        if !self.selection.enabled(part.kind()) {
            return view;
        }
        let Some(file) = self.wanted[part as usize]
            .as_ref()
            .and_then(|key| self.file_of(key))
        else {
            return view;
        };
        view.name = file.name();
        view.author = file.author();
        view.icon = file.info.icon.clone();
        let name = &view.name;
        let (state, line) = match file.stage {
            Stage::Loading(Progress::Reading) => (ModelState::Loading, format!("Loading {name}…")),
            Stage::Loading(Progress::Downloading) => {
                (ModelState::Loading, format!("Downloading {name}…"))
            }
            Stage::Loading(Progress::Converting) => {
                (ModelState::Converting, format!("Converting {name}…"))
            }
            Stage::Converted | Stage::Installing(_) => {
                (ModelState::Loading, format!("Preparing {name}…"))
            }
            Stage::Ready(_) => (ModelState::Active, self.drawn_line(part, file)),
            Stage::Failed => {
                view.error = true;
                let state = if self.drawing(part).is_some() {
                    ModelState::Active
                } else {
                    ModelState::Error
                };
                (state, file.error.clone())
            }
        };
        view.state = state;
        view.line = line;
        view
    }

    fn drawn_line(&self, part: Part, file: &File) -> String {
        let name = file.name();
        let hand = match part {
            Part::TrailLeft => Some(0),
            Part::TrailRight => Some(1),
            _ => None,
        };
        if let Some(hand) = hand {
            if file.trails(hand) == Some(0) {
                return format!("{name} has no trail for this hand: none draws.");
            }
        }
        if file.supplies() & part.bit() == 0 {
            return format!(
                "{name} has no {}: the game's draw.",
                part.label().to_lowercase()
            );
        }
        let author = file.author();
        let by = if author.is_empty() {
            String::new()
        } else {
            format!(" by {author}")
        };
        let untranslated = if file.untranslated() {
            " (some effects could not be translated)"
        } else {
            ""
        };
        format!("{name}{by}{untranslated}")
    }

    pub fn parts(&self, kind: ModelKind) -> Vec<PartView> {
        Part::of(kind).iter().map(|p| self.part(*p)).collect()
    }

    pub fn uploads(&self) -> Vec<&'static str> {
        [Part::SaberLeft, Part::SaberRight, Part::Notes, Part::Bombs]
            .into_iter()
            .filter(|part| {
                self.drawing(*part)
                    .is_some_and(|f| f.supplies() & part.bit() != 0)
            })
            .flat_map(|part| part.reesabers_lists().iter().copied())
            .collect()
    }

    pub fn snapshot(&self, kind: ModelKind) -> Json {
        let parts = self.parts(kind);
        let text = |value: &str| {
            if value.is_empty() {
                Json::Null
            } else {
                Json::str(value)
            }
        };
        let status = aggregate(&parts);
        let first = parts
            .iter()
            .find(|p| p.state == ModelState::Active && !p.error)
            .or_else(|| parts.iter().find(|p| !p.name.is_empty()));
        let error = parts.iter().find(|p| p.error).map(|p| p.line.as_str());
        let part_json = |p: &PartView| {
            Json::Obj(vec![
                ("status".into(), Json::str(p.state.as_str())),
                ("choice".into(), Json::str(&p.choice)),
                ("name".into(), text(&p.name)),
                ("author".into(), text(&p.author)),
                (
                    "error".into(),
                    if p.error { text(&p.line) } else { Json::Null },
                ),
            ])
        };
        let parts_json: Object = parts
            .iter()
            .map(|p| (p.part.id().to_owned(), part_json(p)))
            .collect();
        Json::Obj(vec![
            ("status".into(), Json::str(status.as_str())),
            ("name".into(), first.map_or(Json::Null, |p| text(&p.name))),
            (
                "author".into(),
                first.map_or(Json::Null, |p| text(&p.author)),
            ),
            ("error".into(), error.map_or(Json::Null, text)),
            ("parts".into(), Json::Obj(parts_json)),
        ])
    }
}

fn aggregate(parts: &[PartView]) -> ModelState {
    let any = |state: ModelState| parts.iter().any(|p| p.state == state);
    if any(ModelState::Converting) {
        ModelState::Converting
    } else if any(ModelState::Loading) {
        ModelState::Loading
    } else if any(ModelState::Active) {
        ModelState::Active
    } else if any(ModelState::Error) {
        ModelState::Error
    } else {
        ModelState::Default
    }
}
