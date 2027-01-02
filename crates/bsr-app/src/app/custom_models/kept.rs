use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bsr_shell_core::json;
use bsr_shell_play::custom_models::{Library, LibraryEntry};

const INDEX: &str = "index.json";

#[derive(Default)]
pub(super) struct Kept {
    pub(super) library: Library,
    dir: Option<PathBuf>,
    loaded: bool,
    unkept: HashMap<String, Arc<Vec<u8>>>,
}

fn file_path(dir: &Path, md5: &str) -> PathBuf {
    dir.join(format!("{md5}.bin"))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path)
}

impl Kept {
    pub(super) fn loaded(&self) -> bool {
        self.loaded
    }

    pub(super) fn load(&mut self, dir: Option<PathBuf>) {
        self.loaded = true;
        self.dir = dir;
        let Some(dir) = &self.dir else {
            return;
        };
        let index = std::fs::read_to_string(dir.join(INDEX))
            .ok()
            .and_then(|text| json::parse(&text).ok());
        let mut library = index
            .map(|index| Library::from_json(&index))
            .unwrap_or_default();
        library.retain_files(|md5| file_path(dir, md5).is_file());
        self.library = library;
    }

    fn save_index(&self) -> Result<(), String> {
        let dir = self.dir.as_ref().ok_or("no folder")?;
        let text = self.library.to_json().stringify();
        write_atomic(&dir.join(INDEX), text.as_bytes()).map_err(|e| e.to_string())
    }

    pub(super) fn add(&mut self, entry: LibraryEntry, bytes: Arc<Vec<u8>>) -> bool {
        let md5 = entry.md5.clone();
        self.library.add(entry);
        let written = self.dir.as_ref().is_some_and(|dir| {
            std::fs::create_dir_all(dir)
                .and_then(|()| write_atomic(&file_path(dir, &md5), &bytes))
                .map_err(|e| eprintln!("custom models: {e}"))
                .is_ok()
        });
        if written && self.save_index().is_ok() {
            self.unkept.remove(&md5);
            return true;
        }
        self.unkept.insert(md5, bytes);
        false
    }

    pub(super) fn named(&mut self, md5: &str, name: &str, author: &str) {
        if self.library.named(md5, name, author) && !self.unkept.contains_key(md5) {
            let _ = self.save_index();
        }
    }

    pub(super) fn remove(&mut self, md5: &str) {
        if self.library.remove(md5).is_none() {
            return;
        }
        if self.unkept.remove(md5).is_none() {
            if let Some(dir) = &self.dir {
                let _ = std::fs::remove_file(file_path(dir, md5));
            }
        }
        let _ = self.save_index();
    }

    pub(super) fn source(&self, md5: &str) -> Result<Arc<Vec<u8>>, PathBuf> {
        if let Some(bytes) = self.unkept.get(md5) {
            return Ok(bytes.clone());
        }
        let dir = self.dir.clone().unwrap_or_default();
        Err(file_path(&dir, md5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_shell_play::custom_models::ModelKind;

    fn entry(md5: &str, added: f64) -> LibraryEntry {
        LibraryEntry {
            md5: md5.into(),
            kind: ModelKind::Saber,
            file: "a.saber".into(),
            name: String::new(),
            author: String::new(),
            size: 3,
            added,
            beatmods: None,
        }
    }

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    /// Removes the test's directory on drop: a failed assertion still cleans up, so no
    /// later run inherits this one's files.
    struct Root(PathBuf);

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn keeps_files_beside_the_settings() {
        // The random suffix keeps two runs apart even when a PID is reused.
        let dir = std::env::temp_dir().join(format!(
            "bsr-kept-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        let _root = Root(dir.clone());
        let mut kept = Kept::default();
        kept.load(Some(dir.clone()));
        assert!(kept.add(entry(A, 1.0), Arc::new(vec![1, 2, 3])));
        assert!(kept.add(entry(B, 2.0), Arc::new(vec![4, 5, 6])));
        kept.named(A, "Neon", "Me");
        let mut again = Kept::default();
        again.load(Some(dir.clone()));
        let md5s: Vec<&str> = again
            .library
            .entries()
            .iter()
            .map(|e| e.md5.as_str())
            .collect();
        assert_eq!(md5s, [B, A]);
        assert_eq!(again.library.get(A).unwrap().name, "Neon");
        assert_eq!(
            std::fs::read(again.source(A).unwrap_err()).unwrap(),
            [1, 2, 3]
        );
        again.remove(A);
        assert!(!file_path(&dir, A).exists());
        let mut third = Kept::default();
        third.load(Some(dir.clone()));
        assert_eq!(third.library.entries().len(), 1);
        std::fs::remove_file(file_path(&dir, B)).unwrap();
        let mut fourth = Kept::default();
        fourth.load(Some(dir.clone()));
        assert!(fourth.library.entries().is_empty());
    }

    #[test]
    fn without_a_folder_files_last_the_run() {
        let mut kept = Kept::default();
        kept.load(None);
        assert!(!kept.add(entry(A, 1.0), Arc::new(vec![7])));
        assert_eq!(*kept.source(A).unwrap(), vec![7]);
        kept.remove(A);
        assert!(kept.library.entries().is_empty());
    }
}
