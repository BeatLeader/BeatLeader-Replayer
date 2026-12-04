//! state.json beside the settings file: the app's own state, which a settings export never carries. Written
//! atomically on change; read-only with --no-save.

use std::path::PathBuf;

use bsr_shell_core::json::{self, Json};

pub struct Store {
    path: Option<PathBuf>,
    values: Vec<(String, Json)>,
    read_only: bool,
}

impl Store {
    pub fn open(settings: Option<&PathBuf>, read_only: bool) -> Store {
        let path = settings
            .and_then(|s| s.parent())
            .map(|d| d.join("state.json"));
        let values = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| json::parse(&t).ok())
            .and_then(|j| match j {
                Json::Obj(o) => Some(o),
                _ => None,
            });
        Store {
            path,
            values: values.unwrap_or_default(),
            read_only,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        json::obj_get(&self.values, key)
    }

    pub fn text(&self, key: &str) -> Option<String> {
        self.get(key).and_then(Json::as_str).map(str::to_owned)
    }

    pub fn set(&mut self, key: &str, value: Json) {
        if self.get(key) == Some(&value) {
            return;
        }
        json::obj_set(&mut self.values, key, value);
        self.save();
    }

    fn save(&self) {
        let Some(p) = self.path.as_ref().filter(|_| !self.read_only) else {
            return;
        };
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = p.with_extension("json.part");
        if std::fs::write(&tmp, Json::Obj(self.values.clone()).stringify_pretty()).is_ok() {
            let _ = std::fs::rename(&tmp, p);
        }
    }
}
