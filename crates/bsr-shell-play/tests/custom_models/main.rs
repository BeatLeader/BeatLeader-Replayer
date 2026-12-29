use bsr_shell_core::json::{self, Json};
use bsr_shell_play::custom_models::{Command, LibraryEntry, ModelKind, ModelRef, Selection};

mod beatmods;
mod library;
mod profiles;
mod refs;
mod session;
mod views;

const A: &str = "0123456789abcdef0123456789abcdef";
const B: &str = "fedcba9876543210fedcba9876543210";
const C: &str = "00000000000000000000000000000000";

fn settings(pairs: &[(&str, Json)]) -> Selection {
    let pairs: Vec<(String, Json)> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    Selection::read(&|key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()))
}

fn on(kind: ModelKind) -> (&'static str, Json) {
    (kind.enabled_key(), Json::Bool(true))
}

fn s(text: &str) -> Json {
    Json::str(text)
}

fn lib(md5: &str) -> ModelRef {
    ModelRef::Library(md5.into())
}

fn report(text: &str) -> Json {
    json::parse(text).unwrap()
}

fn loads(commands: &[Command]) -> Vec<(u32, ModelRef)> {
    commands
        .iter()
        .filter_map(|c| match c {
            Command::Load { file, source, .. } => Some((*file, source.clone())),
            _ => None,
        })
        .collect()
}

fn entry(md5: &str, kind: ModelKind, added: f64) -> LibraryEntry {
    LibraryEntry {
        md5: md5.into(),
        kind,
        file: format!("{md5}.bin"),
        name: String::new(),
        author: String::new(),
        size: 1536,
        added,
        beatmods: None,
    }
}
