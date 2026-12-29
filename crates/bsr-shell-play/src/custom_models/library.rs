use bsr_shell_core::json::{Json, Object};

use super::selection::ModelRef;
use super::ModelKind;

#[derive(Clone, Debug, PartialEq)]
pub struct BeatModsInfo {
    pub id: u64,
    pub name: String,
    pub icon: String,
    pub uploader: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LibraryEntry {
    pub md5: String,
    pub kind: ModelKind,
    pub file: String,
    pub name: String,
    pub author: String,
    pub size: u64,
    pub added: f64,
    pub beatmods: Option<BeatModsInfo>,
}

fn text(json: &Json, key: &str) -> String {
    json.get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn number(json: &Json, key: &str) -> f64 {
    json.get(key)
        .and_then(Json::as_f64)
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
}

impl LibraryEntry {
    pub fn source(&self) -> ModelRef {
        match &self.beatmods {
            Some(info) => ModelRef::BeatMods(info.id),
            None => ModelRef::Library(self.md5.clone()),
        }
    }

    pub fn matches(&self, source: &ModelRef) -> bool {
        match source {
            ModelRef::Library(md5) => *md5 == self.md5,
            ModelRef::BeatMods(id) => self.beatmods.as_ref().is_some_and(|b| b.id == *id),
            _ => false,
        }
    }

    pub fn display_name(&self) -> String {
        [
            self.name.as_str(),
            self.beatmods.as_ref().map_or("", |b| b.name.as_str()),
            self.file.as_str(),
        ]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or("")
        .to_owned()
    }

    pub fn display_author(&self) -> String {
        if self.author.is_empty() {
            self.beatmods
                .as_ref()
                .map_or_else(String::new, |b| b.uploader.clone())
        } else {
            self.author.clone()
        }
    }

    pub fn icon(&self) -> Option<&str> {
        self.beatmods
            .as_ref()
            .map(|b| b.icon.as_str())
            .filter(|icon| !icon.is_empty())
    }

    pub fn to_json(&self) -> Json {
        let mut object: Object = vec![
            ("md5".into(), Json::str(&self.md5)),
            ("kind".into(), Json::str(self.kind.id())),
            ("file".into(), Json::str(&self.file)),
            ("name".into(), Json::str(&self.name)),
            ("author".into(), Json::str(&self.author)),
            ("size".into(), Json::Num(self.size as f64)),
            ("added".into(), Json::Num(self.added)),
        ];
        if let Some(b) = &self.beatmods {
            object.push((
                "beatmods".into(),
                Json::Obj(vec![
                    ("id".into(), Json::Num(b.id as f64)),
                    ("name".into(), Json::str(&b.name)),
                    ("icon".into(), Json::str(&b.icon)),
                    ("uploader".into(), Json::str(&b.uploader)),
                ]),
            ));
        }
        Json::Obj(object)
    }

    pub fn from_json(json: &Json) -> Option<LibraryEntry> {
        let md5 = text(json, "md5").to_ascii_lowercase();
        if !matches!(ModelRef::parse(&md5), ModelRef::Library(_)) {
            return None;
        }
        let kind = text(json, "kind").parse().ok()?;
        let beatmods = json.get("beatmods").and_then(|b| {
            let id = number(b, "id");
            (id >= 1.0).then(|| BeatModsInfo {
                id: id as u64,
                name: text(b, "name"),
                icon: text(b, "icon"),
                uploader: text(b, "uploader"),
            })
        });
        Some(LibraryEntry {
            md5,
            kind,
            file: text(json, "file"),
            name: text(json, "name"),
            author: text(json, "author"),
            size: number(json, "size").max(0.0) as u64,
            added: number(json, "added"),
            beatmods,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    entries: Vec<LibraryEntry>,
}

impl Library {
    pub fn from_json(json: &Json) -> Library {
        let mut library = Library::default();
        for entry in json
            .as_array()
            .unwrap_or(&[])
            .iter()
            .filter_map(LibraryEntry::from_json)
        {
            library.add(entry);
        }
        library
    }

    pub fn to_json(&self) -> Json {
        Json::Arr(self.entries.iter().map(LibraryEntry::to_json).collect())
    }

    pub fn entries(&self) -> &[LibraryEntry] {
        &self.entries
    }

    pub fn of_kind(&self, kind: ModelKind) -> impl Iterator<Item = &LibraryEntry> {
        self.entries.iter().filter(move |e| e.kind == kind)
    }

    pub fn get(&self, md5: &str) -> Option<&LibraryEntry> {
        self.entries.iter().find(|e| e.md5 == md5)
    }

    pub fn find(&self, kind: ModelKind, source: &ModelRef) -> Option<&LibraryEntry> {
        self.entries
            .iter()
            .find(|e| e.kind == kind && e.matches(source))
    }

    pub fn add(&mut self, mut entry: LibraryEntry) {
        if let Some(k) = self.entries.iter().position(|e| e.md5 == entry.md5) {
            let old = self.entries.remove(k);
            if entry.beatmods.is_none() {
                entry.beatmods = old.beatmods;
            }
            if entry.name.is_empty() {
                entry.name = old.name;
                entry.author = old.author;
            }
        }
        let at = self
            .entries
            .iter()
            .position(|e| e.added < entry.added)
            .unwrap_or(self.entries.len());
        self.entries.insert(at, entry);
    }

    pub fn named(&mut self, md5: &str, name: &str, author: &str) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.md5 == md5) else {
            return false;
        };
        if entry.name == name && entry.author == author {
            return false;
        }
        entry.name = name.to_owned();
        entry.author = author.to_owned();
        true
    }

    pub fn retain_files(&mut self, has_file: impl Fn(&str) -> bool) {
        self.entries.retain(|e| has_file(&e.md5));
    }

    pub fn remove(&mut self, md5: &str) -> Option<LibraryEntry> {
        let k = self.entries.iter().position(|e| e.md5 == md5)?;
        Some(self.entries.remove(k))
    }

    pub fn bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.size).sum()
    }
}

pub fn size_text(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else {
        format!(
            "{} KB",
            (b / 1024.0).ceil().max(if bytes > 0 { 1.0 } else { 0.0 })
        )
    }
}

pub fn library_line(library: &Library, kind: ModelKind) -> String {
    let count = library.of_kind(kind).count();
    let kept = match count {
        0 => format!("No {} kept yet", kind.many()),
        1 => format!("1 {} kept", kind.id()),
        n => format!("{n} {} kept", kind.many()),
    };
    if library.entries().is_empty() {
        return format!("{kept}.");
    }
    format!(
        "{kept}; all kept models use {}.",
        size_text(library.bytes())
    )
}
