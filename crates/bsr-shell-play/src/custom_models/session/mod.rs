use bsr_shell_core::json::Json;

use super::selection::{Choice, FileKey, ModelRef, Part, Selection};
use super::ModelKind;

mod adds;
mod status;

pub use adds::Adds;
pub use status::{default_name, report_names, url_name, PartView};

pub const MAX_SOURCES: usize = 8;
const PARKED: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Load {
        file: u32,
        kind: ModelKind,
        source: ModelRef,
    },
    Forget {
        file: u32,
    },
    Begin {
        slot: usize,
        file: u32,
        kind: ModelKind,
    },
    Parts {
        slot: usize,
        mask: u32,
    },
    Clear {
        slot: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Reading,
    Downloading,
    Converting,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileInfo {
    pub name: String,
    pub author: String,
    pub icon: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Loading(Progress),
    Converted,
    Installing(usize),
    Ready(usize),
    Failed,
}

#[derive(Clone, Debug)]
struct File {
    id: u32,
    key: FileKey,
    stage: Stage,
    info: FileInfo,
    report: Json,
    error: String,
    parked: Option<u64>,
}

impl File {
    fn slot(&self) -> Option<usize> {
        match self.stage {
            Stage::Installing(slot) | Stage::Ready(slot) => Some(slot),
            _ => None,
        }
    }
}

pub struct Models {
    selection: Selection,
    wanted: [Option<FileKey>; 8],
    files: Vec<File>,
    slots: [Option<u32>; MAX_SOURCES],
    masks: [u32; MAX_SOURCES],
    drawn: [Option<usize>; 8],
    commands: Vec<Command>,
    next_id: u32,
    clock: u64,
}

impl Default for Models {
    fn default() -> Models {
        Models::new()
    }
}

impl Models {
    pub fn new() -> Models {
        Models {
            selection: Selection {
                enabled: [false; 3],
                choices: Part::ALL.map(|_| Choice::Model(ModelRef::None)),
            },
            wanted: Default::default(),
            files: Vec::new(),
            slots: [None; MAX_SOURCES],
            masks: [0; MAX_SOURCES],
            drawn: [None; 8],
            commands: Vec::new(),
            next_id: 1,
            clock: 0,
        }
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn select(&mut self, selection: Selection) {
        self.selection = selection;
        self.wanted = self.selection.wanted();
        for key in self.wanted.clone().into_iter().flatten() {
            if self.file_of(&key).is_none() {
                let id = self.next_id;
                self.next_id += 1;
                self.files.push(File {
                    id,
                    key: key.clone(),
                    stage: Stage::Loading(Progress::Reading),
                    info: FileInfo::default(),
                    report: Json::Null,
                    error: String::new(),
                    parked: None,
                });
                self.commands.push(Command::Load {
                    file: id,
                    kind: key.kind,
                    source: key.source,
                });
            }
        }
        self.settle();
    }

    pub fn retry(&mut self) {
        let failed: Vec<u32> = self
            .files
            .iter()
            .filter(|f| f.stage == Stage::Failed)
            .map(|f| f.id)
            .collect();
        self.files.retain(|f| f.stage != Stage::Failed);
        for file in failed {
            self.commands.push(Command::Forget { file });
        }
        let selection = self.selection.clone();
        self.select(selection);
    }

    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    pub fn progress(&mut self, file: u32, progress: Progress, info: FileInfo) {
        if let Some(f) = self.file_mut(file) {
            if matches!(f.stage, Stage::Loading(_)) {
                f.stage = Stage::Loading(progress);
                f.info = info;
            }
        }
    }

    pub fn converted(&mut self, file: u32) {
        if let Some(f) = self.file_mut(file) {
            if matches!(f.stage, Stage::Loading(_)) {
                f.stage = Stage::Converted;
            }
        }
        self.settle();
    }

    pub fn failed(&mut self, file: u32, error: &str) {
        let Some(k) = self.files.iter().position(|f| f.id == file) else {
            return;
        };
        if let Some(slot) = self.files[k].slot() {
            self.free(slot);
        }
        let f = &mut self.files[k];
        f.stage = Stage::Failed;
        f.error = error.to_owned();
        self.settle();
    }

    pub fn installed(&mut self, slot: usize, report: Json) {
        let Some(id) = self.slots.get(slot).copied().flatten() else {
            return;
        };
        if let Some(f) = self.file_mut(id) {
            if f.stage == Stage::Installing(slot) {
                f.stage = Stage::Ready(slot);
                f.report = report;
                f.error.clear();
            }
        }
        self.settle();
    }

    pub fn install_failed(&mut self, slot: usize, error: &str) {
        if let Some(id) = self.slots.get(slot).copied().flatten() {
            self.failed(id, error);
        }
    }

    pub fn installing(&self) -> Vec<usize> {
        self.files
            .iter()
            .filter_map(|f| match f.stage {
                Stage::Installing(slot) => Some(slot),
                _ => None,
            })
            .collect()
    }

    pub fn settled(&self) -> bool {
        self.files.iter().all(|f| {
            matches!(f.stage, Stage::Ready(_) | Stage::Failed)
                || (f.stage == Stage::Converted && f.parked.is_some())
        })
    }

    pub fn slot_file(&self, slot: usize) -> Option<(&FileKey, &Json)> {
        let id = self.slots.get(slot).copied().flatten()?;
        let f = self.files.iter().find(|f| f.id == id)?;
        Some((&f.key, &f.report))
    }

    pub fn error_of(&self, kind: ModelKind, source: &ModelRef) -> Option<&str> {
        self.files
            .iter()
            .find(|f| f.key.kind == kind && f.key.source == *source && f.stage == Stage::Failed)
            .map(|f| f.error.as_str())
    }

    pub fn masks(&self) -> [u32; MAX_SOURCES] {
        self.masks
    }

    fn file_of(&self, key: &FileKey) -> Option<&File> {
        self.files.iter().find(|f| f.key == *key)
    }

    fn file_mut(&mut self, id: u32) -> Option<&mut File> {
        self.files.iter_mut().find(|f| f.id == id)
    }

    fn free(&mut self, slot: usize) {
        if self.slots[slot].take().is_some() {
            self.commands.push(Command::Clear { slot });
        }
        self.masks[slot] = 0;
        for drawn in &mut self.drawn {
            if *drawn == Some(slot) {
                *drawn = None;
            }
        }
    }

    fn wanted_file(&self, id: u32) -> bool {
        let Some(f) = self.files.iter().find(|f| f.id == id) else {
            return false;
        };
        self.wanted.iter().flatten().any(|key| *key == f.key)
    }

    fn settle(&mut self) {
        for part in Part::ALL {
            let p = part as usize;
            match &self.wanted[p] {
                None => self.drawn[p] = None,
                Some(key) => match self.file_of(key).map(|f| f.stage) {
                    Some(Stage::Ready(slot)) => self.drawn[p] = Some(slot),
                    // A saber URL that answers 404 or doesn't convert draws the game's sabers, not the previous player's
                    Some(Stage::Failed) if key.is_saber_url() => self.drawn[p] = None,
                    _ => {}
                },
            }
        }
        let mut masks = [0u32; MAX_SOURCES];
        for part in Part::ALL {
            if let Some(slot) = self.drawn[part as usize] {
                masks[slot] |= part.bit();
            }
        }
        for slot in 0..MAX_SOURCES {
            let Some(id) = self.slots[slot] else {
                continue;
            };
            if masks[slot] == 0 && !self.wanted_file(id) {
                self.free(slot);
                self.clock += 1;
                let clock = self.clock;
                if let Some(f) = self.file_mut(id) {
                    f.stage = Stage::Converted;
                    f.parked = Some(clock);
                }
            }
        }
        let mut gone = Vec::new();
        for f in &mut self.files {
            let wanted = self.wanted.iter().flatten().any(|key| *key == f.key);
            if wanted {
                f.parked = None;
                continue;
            }
            match f.stage {
                Stage::Loading(_) | Stage::Failed => gone.push(f.id),
                Stage::Converted if f.parked.is_none() => {
                    self.clock += 1;
                    f.parked = Some(self.clock);
                }
                _ => {}
            }
        }
        let mut parked: Vec<(u64, u32)> = self
            .files
            .iter()
            .filter(|f| f.stage == Stage::Converted)
            .filter_map(|f| Some((f.parked?, f.id)))
            .collect();
        parked.sort();
        let extra = parked.len().saturating_sub(PARKED);
        gone.extend(parked.into_iter().take(extra).map(|(_, id)| id));
        for id in gone {
            self.commands.push(Command::Forget { file: id });
            self.files.retain(|f| f.id != id);
        }
        let waiting: Vec<u32> = self
            .files
            .iter()
            .filter(|f| f.stage == Stage::Converted && f.parked.is_none())
            .map(|f| f.id)
            .collect();
        for id in waiting {
            let slot = match self.slots.iter().position(Option::is_none) {
                Some(slot) => slot,
                None => {
                    let Some(slot) = (0..MAX_SOURCES)
                        .find(|s| self.slots[*s].is_some_and(|other| !self.wanted_file(other)))
                    else {
                        continue;
                    };
                    let other = self.slots[slot].unwrap();
                    self.free(slot);
                    self.clock += 1;
                    let clock = self.clock;
                    if let Some(f) = self.file_mut(other) {
                        f.stage = Stage::Converted;
                        f.parked = Some(clock);
                    }
                    slot
                }
            };
            let kind = self.file_mut(id).map(|f| {
                f.stage = Stage::Installing(slot);
                f.key.kind
            });
            let Some(kind) = kind else {
                continue;
            };
            self.slots[slot] = Some(id);
            self.commands.push(Command::Begin {
                slot,
                file: id,
                kind,
            });
            self.commands.push(Command::Parts { slot, mask: 0 });
            self.masks[slot] = 0;
        }
        for slot in 0..MAX_SOURCES {
            let mask = self.drawn.iter().enumerate().fold(0, |mask, (p, drawn)| {
                if *drawn == Some(slot) {
                    mask | Part::ALL[p].bit()
                } else {
                    mask
                }
            });
            if self.slots[slot].is_some() && mask != self.masks[slot] {
                self.masks[slot] = mask;
                self.commands.push(Command::Parts { slot, mask });
            }
        }
    }
}
