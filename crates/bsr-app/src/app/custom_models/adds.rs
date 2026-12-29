use std::path::Path;
use std::sync::Arc;

use bsr_shell_play::custom_models::{
    add_button, md5_hex, url_name, Host, LibraryEntry, ModelError, ModelKind, ModelRef, MAX_BYTES,
};

use super::super::App;
use super::{download_error, error_text, file_name, model_get, now_ms, read_file, CustomModels};
use crate::background::Task;
use crate::net::Reply;

pub(super) enum Fetch {
    Reading(Task<Result<Vec<u8>, String>>),
    Fetching(u64),
}

pub(super) struct Add {
    add: u64,
    kind: ModelKind,
    name: String,
    fetch: Fetch,
}

type Used = Option<(ModelKind, String)>;

impl CustomModels {
    fn add_start(&mut self, kind: ModelKind, name: String, line: String, fetch: Fetch) {
        let add = self.adds.start(kind, line);
        self.pending.push(Add {
            add,
            kind,
            name,
            fetch,
        });
        self.serial += 1;
    }

    fn add_failed(&mut self, kind: ModelKind, error: String) {
        self.adds.failed(kind, error);
        self.serial += 1;
    }

    fn add_done(&mut self, add: Add, done: Result<Arc<Vec<u8>>, String>) -> Used {
        let kind = add.kind;
        let bytes = match done {
            Ok(bytes) if bytes.is_empty() => Err(error_text(kind, ModelError::Unconvertible)),
            Ok(bytes) if bytes.len() as u64 > MAX_BYTES => {
                Err(error_text(kind, ModelError::TooBig))
            }
            done => done,
        };
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(e) => {
                self.add_failed(kind, e);
                return None;
            }
        };
        let md5 = md5_hex(&bytes);
        let kept = self.kept.add(
            LibraryEntry {
                md5: md5.clone(),
                kind,
                file: add.name,
                name: String::new(),
                author: String::new(),
                size: bytes.len() as u64,
                added: now_ms(),
                beatmods: None,
            },
            bytes,
        );
        self.serial += 1;
        if !self.adds.kept(kind, add.add, kept, Host::Native) {
            return None;
        }
        let source = self
            .kept
            .library
            .get(&md5)
            .map_or(ModelRef::Library(md5), LibraryEntry::source);
        Some((kind, source.text()))
    }

    fn poll_adds(&mut self) -> Vec<(ModelKind, String)> {
        let mut used = Vec::new();
        let mut k = 0;
        while k < self.pending.len() {
            let Fetch::Reading(task) = &mut self.pending[k].fetch else {
                k += 1;
                continue;
            };
            let Some(read) = task.poll() else {
                k += 1;
                continue;
            };
            let add = self.pending.remove(k);
            let done = match read {
                Some(read) => read.map(Arc::new),
                None => Err(error_text(add.kind, ModelError::Unconvertible)),
            };
            used.extend(self.add_done(add, done));
        }
        used
    }

    fn add_reply(&mut self, reply: &Reply) -> Option<Used> {
        let k = self
            .pending
            .iter()
            .position(|add| matches!(add.fetch, Fetch::Fetching(id) if id == reply.id))?;
        let add = self.pending.remove(k);
        let done = match &reply.result {
            Ok(bytes) => Ok(Arc::new(bytes.clone())),
            Err(e) => Err(download_error(add.kind, reply, e, None)),
        };
        Some(self.add_done(add, done))
    }
}

impl App {
    pub(in crate::app) fn custom_upload(&mut self, kind: ModelKind, path: &Path) {
        let name = file_name(path);
        let line = format!("Adding {name}\u{2026}");
        let read = Fetch::Reading(read_file(kind, path.to_owned()));
        self.custom.add_start(kind, name, line, read);
    }

    pub(super) fn custom_add_url(&mut self, kind: ModelKind, url: &str) {
        let url = url.trim();
        let name = url_name(url).unwrap_or_else(|| kind.unnamed());
        if !url::Url::parse(url).is_ok_and(|u| Host::Native.fetches(u.scheme())) {
            let error = error_text(kind, ModelError::Scheme);
            self.custom.adds.start(kind, error.clone());
            return self.custom.add_failed(kind, error);
        }
        let line = format!("Downloading {name}\u{2026}");
        let request = Fetch::Fetching(model_get(&mut self.net, url));
        self.custom.add_start(kind, name, line, request);
    }

    pub(super) fn custom_poll_adds(&mut self) {
        for (kind, source) in self.custom.poll_adds() {
            self.custom_use(kind, add_button(kind), &source);
        }
    }

    pub(super) fn custom_add_reply(&mut self, reply: &Reply) -> bool {
        let Some(used) = self.custom.add_reply(reply) else {
            return false;
        };
        if let Some((kind, source)) = used {
            self.custom_use(kind, add_button(kind), &source);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{Failure, Target};

    fn reply(id: u64, result: Result<Vec<u8>, Failure>) -> Reply {
        Reply {
            id,
            target: Target::Url(format!("https://example.com/{id}.saber")),
            result,
            from: "net",
            ms: 0.0,
            status: Some(200),
        }
    }

    fn fetching(custom: &mut CustomModels, kind: ModelKind, name: &str, id: u64) {
        let line = format!("Downloading {name}\u{2026}");
        custom.add_start(kind, name.into(), line, Fetch::Fetching(id));
    }

    fn names(custom: &CustomModels) -> Vec<String> {
        let mut names: Vec<String> = custom
            .kept
            .library
            .entries()
            .iter()
            .map(|e| e.file.clone())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn quick_adds_keep_both_and_use_the_last_started() {
        for later_first in [true, false] {
            let mut custom = CustomModels::default();
            custom.kept.load(None);
            fetching(&mut custom, ModelKind::Saber, "A.saber", 1);
            fetching(&mut custom, ModelKind::Saber, "B.saber", 2);
            assert_eq!(
                custom.adds.line(ModelKind::Saber).cloned(),
                Some(("Downloading B.saber\u{2026}".into(), false))
            );
            let a = reply(1, Ok(vec![1; 8]));
            let b = reply(2, Ok(vec![2; 8]));
            let order = if later_first { [b, a] } else { [a, b] };
            let used: Vec<Used> = order
                .iter()
                .map(|r| custom.add_reply(r).expect("a pending add"))
                .collect();
            let b_source = ModelRef::Library(md5_hex(&[2; 8])).text();
            let expected = if later_first {
                vec![Some((ModelKind::Saber, b_source)), None]
            } else {
                vec![
                    Some((ModelKind::Saber, ModelRef::Library(md5_hex(&[1; 8])).text())),
                    Some((ModelKind::Saber, b_source)),
                ]
            };
            assert_eq!(used, expected, "later first: {later_first}");
            assert_eq!(names(&custom), ["A.saber", "B.saber"]);
            assert!(custom.pending.is_empty());
            assert_eq!(
                custom.adds.line(ModelKind::Saber).cloned(),
                Some((error_text(ModelKind::Saber, ModelError::NotKept), false))
            );
        }
    }

    #[test]
    fn an_earlier_add_still_shows_its_error() {
        let mut custom = CustomModels::default();
        custom.kept.load(None);
        fetching(&mut custom, ModelKind::Note, "A.bloq", 1);
        fetching(&mut custom, ModelKind::Note, "B.bloq", 2);
        let missing = Failure {
            status: Some(404),
            message: "https://example.com/1.saber".into(),
            body: Vec::new(),
            too_big: false,
        };
        let mut a = reply(1, Err(missing));
        a.status = Some(404);
        assert_eq!(custom.add_reply(&a), Some(None));
        let failed = error_text(ModelKind::Note, ModelError::Download(404));
        assert_eq!(
            custom.adds.line(ModelKind::Note).cloned(),
            Some((failed, true))
        );
        assert!(custom
            .add_reply(&reply(2, Ok(vec![3; 8])))
            .unwrap()
            .is_some());
        assert_eq!(names(&custom), ["B.bloq"]);
        assert_eq!(custom.add_reply(&reply(2, Ok(vec![3; 8]))), None);
    }
}
