//! The game-derived data files by content-hashed name, from web/data.js embedded at build time: the exe asks for
//! exactly the files it was built with. `--data-dir <web>` reads a web folder's files instead (development).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::de::Deserializer;
use serde::Deserialize;
use serde_json::Value;

const DATA_JS: &str = include_str!("../../../web/data.js");
const DATA_PREFIX: &str = "export const DATA = ";
/// The pack of a scene data.js does not name.
const DEFAULT_PACK: &str = "weave";

pub const CLASSIC: &str = "classic";
/// The classic stage's pack (not game-derived), embedded in the exe.
pub const CLASSIC_PACK: &[u8] = include_bytes!("../../../web/assets/classic.bsenv.gz");

#[derive(Default, Deserialize)]
#[serde(default)]
struct Manifest {
    /// Environment scene -> pack.
    #[serde(deserialize_with = "strings")]
    scenes: HashMap<String, String>,
    /// Pack -> file name.
    #[serde(deserialize_with = "strings")]
    packs: HashMap<String, String>,
    #[serde(deserialize_with = "crate::net::json::opt_string")]
    objects: Option<String>,
    #[serde(deserialize_with = "crate::net::json::opt_string")]
    sfx: Option<String>,
}

/// An object's string values; anything else is left out.
fn strings<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<String, String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Object(o) => o
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_owned())))
            .collect(),
        _ => HashMap::new(),
    })
}

pub struct Data {
    manifest: Manifest,
    dir: Option<PathBuf>,
}

pub enum Location {
    Url(String),
    File(PathBuf),
}

impl Data {
    pub fn new(dir: Option<PathBuf>) -> Data {
        let start = DATA_JS.find(DATA_PREFIX).expect("data.js: DATA") + DATA_PREFIX.len();
        let text = DATA_JS[start..].trim_end().trim_end_matches(';');
        let value: Value = serde_json::from_str(text).expect("data.js: its JSON");
        Data {
            manifest: crate::net::json::from_value(value),
            dir,
        }
    }

    pub fn pack_of(&self, scene: &str) -> String {
        self.manifest
            .scenes
            .get(scene)
            .map_or(DEFAULT_PACK, String::as_str)
            .to_owned()
    }

    fn locate(&self, name: &str, local: &Path) -> Location {
        match &self.dir {
            Some(dir) => Location::File(dir.join(local)),
            None => Location::Url(bsr_shell::sources::data_url(name)),
        }
    }

    pub fn has_pack(&self, pack: &str) -> bool {
        self.manifest.packs.contains_key(pack)
    }

    pub fn pack(&self, pack: &str) -> Option<Location> {
        let name = self.manifest.packs.get(pack)?;
        Some(self.locate(name, &Path::new("envs").join(format!("{pack}.bsenv.gz"))))
    }

    /// The classic pack in the `--data-dir` folder; None: the embedded copy.
    pub fn classic_file(&self) -> Option<PathBuf> {
        self.dir
            .as_ref()
            .map(|d| d.join("assets").join("classic.bsenv.gz"))
    }

    pub fn objects(&self) -> Location {
        self.locate(
            self.manifest.objects.as_deref().unwrap(),
            Path::new("objects.bsobj.gz"),
        )
    }

    pub fn sfx(&self) -> Location {
        self.locate(
            self.manifest.sfx.as_deref().unwrap(),
            Path::new("gameclips.bssfx.gz"),
        )
    }
}
